//! The GitHub API surface the live look uses, driven through the `gh` CLI.
//! Reads only: the authenticated login, repositories the credential can
//! see, and repository search. The look never creates a repository.

use std::process::Command;
use std::time::Duration;

use crate::ideas::process::{run_with_timeout, trimmed_detail, ProcessError};
use crate::settings::Settings;

/// One repository as the GitHub API reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub full_name: String,
    pub visibility: String,
    pub description: String,
}

impl Repo {
    /// The repository's own name, after the owner.
    pub fn short_name(&self) -> &str {
        self.full_name
            .rsplit_once('/')
            .map(|(_, name)| name)
            .unwrap_or(self.full_name.as_str())
    }
}

pub trait GhApi {
    fn authenticated_login(&self) -> Result<String, String>;
    /// Every repository of the authenticated account the credential can
    /// see, private ones included.
    fn own_account_repositories(&self) -> Result<Vec<Repo>, String>;
    /// Another owner's public repositories.
    fn owner_repositories(&self, owner: &str) -> Result<Vec<Repo>, String>;
    /// Repository search results for one query.
    fn search_repositories(&self, query: &str) -> Result<Vec<Repo>, String>;
    /// The token's reported scopes, when gh reports them. A classic token
    /// without the `repo` scope cannot see private repositories.
    fn token_scopes(&self) -> Option<String>;
}

pub struct GhCli {
    timeout: Duration,
}

impl GhCli {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            timeout: Duration::from_secs(settings.ideas.request_timeout_seconds),
        }
    }

    fn api(&self, paginate: bool, endpoint: &str, jq: &str) -> Result<String, String> {
        let mut command = Command::new("gh");
        command.arg("api");
        if paginate {
            // Only for endpoints the look wants in full; the search
            // endpoint would page through its whole result set otherwise.
            command.arg("--paginate");
        }
        command.args([endpoint, "--jq", jq]);
        let output = run_with_timeout(command, self.timeout, "gh").map_err(gh_error)?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() {
            let detail = trimmed_detail(&output, 300);
            let code = output.status.code().unwrap_or(1);
            return Err(if detail.is_empty() {
                format!("gh exited with code {code}")
            } else {
                format!("gh exited with code {code}: {detail}")
            });
        }
        Ok(stdout)
    }
}

impl GhApi for GhCli {
    fn authenticated_login(&self) -> Result<String, String> {
        let login = self.api(false, "user", ".login")?;
        let login = login.trim();
        if login.is_empty() {
            return Err("gh returned no login".to_string());
        }
        Ok(login.to_string())
    }

    fn own_account_repositories(&self) -> Result<Vec<Repo>, String> {
        let login = self.authenticated_login()?;
        let lines = self.api(
            true,
            "user/repos?per_page=100&affiliation=owner",
            r#".[] | [.full_name, .visibility, (.description // "")] | @tsv"#,
        )?;
        Ok(repos_owned_by(&parse_repos(&lines), &login))
    }

    fn owner_repositories(&self, owner: &str) -> Result<Vec<Repo>, String> {
        let lines = self.api(
            true,
            &format!("users/{owner}/repos?per_page=100"),
            r#".[] | [.full_name, .visibility, (.description // "")] | @tsv"#,
        )?;
        Ok(repos_owned_by(&parse_repos(&lines), owner))
    }

    fn search_repositories(&self, query: &str) -> Result<Vec<Repo>, String> {
        let lines = self.api(
            false,
            &format!("search/repositories?q={}&per_page=5", encode_query(query)),
            r#".items[] | [.full_name, (.visibility // "public"), (.description // "")] | @tsv"#,
        )?;
        Ok(parse_repos(&lines))
    }

    fn token_scopes(&self) -> Option<String> {
        let mut command = Command::new("gh");
        command.args(["auth", "status", "--json", "hosts"]);
        let output = run_with_timeout(command, self.timeout, "gh").ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).ok()?;
        payload
            .get("hosts")?
            .as_object()?
            .values()
            .filter_map(|entries| entries.as_array())
            .flatten()
            .filter(|entry| {
                entry
                    .get("active")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
            })
            .find_map(|entry| {
                entry
                    .get("scopes")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
    }
}

/// Percent-encoding for one search query value: everything but letters,
/// digits, and the harmless punctuation becomes `%XX` or `+` for a space.
fn encode_query(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// Keeps only repositories whose `full_name` is `owner/name`.
fn repos_owned_by(repos: &[Repo], owner: &str) -> Vec<Repo> {
    repos
        .iter()
        .filter(|repo| {
            repo.full_name
                .split_once('/')
                .map(|(login, _)| login.eq_ignore_ascii_case(owner))
                .unwrap_or(false)
        })
        .cloned()
        .collect()
}

fn parse_repos(output: &str) -> Vec<Repo> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let full_name = fields.next()?.trim().to_string();
            if full_name.is_empty() {
                return None;
            }
            let visibility = fields.next().unwrap_or("").trim().to_string();
            let description = fields.next().unwrap_or("").trim().to_string();
            Some(Repo {
                full_name,
                visibility,
                description,
            })
        })
        .collect()
}

fn gh_error(error: ProcessError) -> String {
    error.into_message(
        "the gh CLI was not found; this part of the live look did not succeed",
        "; this part of the live look did not succeed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_lines_parse_from_tsv() {
        let repos = parse_repos("a/knowledge\tprivate\tA graph\ndgahagan/shelf\tpublic\t\n\n");
        assert_eq!(
            repos,
            vec![
                Repo {
                    full_name: "a/knowledge".into(),
                    visibility: "private".into(),
                    description: "A graph".into(),
                },
                Repo {
                    full_name: "dgahagan/shelf".into(),
                    visibility: "public".into(),
                    description: String::new(),
                },
            ]
        );
    }

    #[test]
    fn the_short_name_drops_the_owner() {
        let repo = Repo {
            full_name: "acme/microservice-impact-map".into(),
            visibility: "public".into(),
            description: String::new(),
        };
        assert_eq!(repo.short_name(), "microservice-impact-map");
    }

    #[test]
    fn repos_owned_by_drops_collaborator_and_org_member_names() {
        let repos = parse_repos(
            "alice/owned\tprivate\t\norg/other\tprivate\tcollab\nalice/second\tpublic\t\n",
        );
        let owned = repos_owned_by(&repos, "alice");
        assert_eq!(owned.len(), 2);
        assert!(owned.iter().all(|r| r.full_name.starts_with("alice/")));
        assert!(!owned.iter().any(|r| r.full_name == "org/other"));
    }

    #[test]
    fn repos_owned_by_matches_the_owner_regardless_of_casing() {
        let repos = parse_repos("OctoCat/owned\tpublic\t\nOctoCat/second\tprivate\t\n");
        let owned = repos_owned_by(&repos, "octocat");
        assert_eq!(owned.len(), 2);
        assert!(owned.iter().any(|repo| repo.full_name == "OctoCat/owned"));
    }

    #[test]
    fn queries_encode_for_the_search_endpoint() {
        assert_eq!(
            encode_query("Microservice Impact Map in:name"),
            "Microservice+Impact+Map+in%3Aname"
        );
        assert_eq!(encode_query("shelf"), "shelf");
    }

    #[test]
    #[ignore = "runs the real gh CLI against github.com"]
    fn the_real_gh_cli_gathers_the_default_owner() {
        let cli = GhCli {
            timeout: Duration::from_secs(120),
        };
        assert_eq!(cli.authenticated_login().unwrap(), "andre-goldmann");
        let scopes = cli.token_scopes().unwrap();
        assert!(scopes.contains("repo"));
        let repos = cli.own_account_repositories().unwrap();
        assert!(repos
            .iter()
            .any(|repo| repo.full_name == "andre-goldmann/medium-md-knowledge-graph-rust"));
        let found = cli.search_repositories("shelf in:name").unwrap();
        assert!(found.iter().any(|repo| repo.full_name == "dgahagan/shelf"));
    }
}
