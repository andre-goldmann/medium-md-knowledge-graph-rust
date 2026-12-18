//! The live look gathered through the `gh` CLI. Own repositories are read
//! from the GitHub API; a failure makes the part not succeeded, and the
//! pass still writes both artifacts. The look only reads: it never creates
//! a repository.
//!
//! The own account's repositories include the private ones the credential
//! can see. For another owner the look reads that owner's public
//! repositories and records the note that private own repositories were
//! not checked.

use std::io::ErrorKind;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::live_look::{LiveLook, LiveLookOutcome, LookPart};
use super::report::ReportIdea;
use crate::settings::Settings;

/// The parts this pass does not gather yet.
const NOT_GATHERED: &str = "this pass did not gather this part of the live look";
const NOT_CHECKED_NOTE: &str = "private own repositories were not checked";

/// One own repository as the GitHub API reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub full_name: String,
    pub visibility: String,
}

/// The GitHub API surface the live look needs, so the branch logic can be
/// driven without the `gh` CLI.
pub trait GhApi {
    fn authenticated_login(&self) -> Result<String, String>;
    /// Every repository of the authenticated account the credential can
    /// see, private ones included.
    fn own_account_repositories(&self) -> Result<Vec<Repo>, String>;
    /// Another owner's public repositories.
    fn owner_repositories(&self, owner: &str) -> Result<Vec<Repo>, String>;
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

    fn api(&self, endpoint: &str, jq: &str) -> Result<String, String> {
        let output = run_gh(
            &[
                "api",
                "--paginate",
                endpoint,
                "--jq",
                jq,
            ],
            self.timeout,
        )?;
        Ok(output)
    }
}

impl GhApi for GhCli {
    fn authenticated_login(&self) -> Result<String, String> {
        let login = self.api("user", ".login")?;
        let login = login.trim();
        if login.is_empty() {
            return Err("gh returned no login".to_string());
        }
        Ok(login.to_string())
    }

    fn own_account_repositories(&self) -> Result<Vec<Repo>, String> {
        let lines = self.api("user/repos?per_page=100", r".[] | [.full_name, .visibility] | @tsv")?;
        Ok(parse_repos(&lines))
    }

    fn owner_repositories(&self, owner: &str) -> Result<Vec<Repo>, String> {
        let lines = self.api(
            &format!("users/{owner}/repos?per_page=100"),
            r".[] | [.full_name, .visibility] | @tsv",
        )?;
        Ok(parse_repos(&lines))
    }
}

/// The live look the pass gathers through `gh`.
pub struct GhLiveLook {
    cli: GhCli,
}

impl GhLiveLook {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            cli: GhCli::from_settings(settings),
        }
    }
}

impl LiveLook for GhLiveLook {
    fn gather(&mut self, _idea: &ReportIdea, owner: &str) -> LiveLookOutcome {
        LiveLookOutcome {
            own_repositories: own_repositories_part(owner, &self.cli),
            public_projects: LookPart::not_succeeded(NOT_GATHERED),
            taken_names: LookPart::not_succeeded(NOT_GATHERED),
            covered_premises: LookPart::not_succeeded(NOT_GATHERED),
        }
    }
}

fn own_repositories_part(owner: &str, gh: &dyn GhApi) -> LookPart {
    let owner = owner.trim();
    let login = match gh.authenticated_login() {
        Ok(login) => login,
        Err(reason) => return LookPart::not_succeeded(&reason),
    };
    let own_account = login.eq_ignore_ascii_case(owner);
    let repos = if own_account {
        gh.own_account_repositories()
    } else {
        gh.owner_repositories(owner)
    };
    match repos {
        Err(reason) => LookPart::not_succeeded(&reason),
        Ok(repos) => {
            let found = repos
                .iter()
                .map(|repo| format!("{} ({})", repo.full_name, repo.visibility))
                .collect();
            let notes = if own_account {
                Vec::new()
            } else {
                vec![NOT_CHECKED_NOTE.to_string()]
            };
            LookPart::Succeeded {
                found,
                not_found: Vec::new(),
                notes,
            }
        }
    }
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
            Some(Repo {
                full_name,
                visibility,
            })
        })
        .collect()
}

fn run_gh(args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = Command::new("gh");
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn().map_err(|err| match err.kind() {
        ErrorKind::NotFound => NOT_FOUND.to_string(),
        _ => format!("gh could not be started: {err}"),
    })?;
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let output = match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => return Err(format!("gh could not be read: {err}")),
        Err(_) => {
            let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
            let _ = rx.recv_timeout(Duration::from_secs(2));
            return Err(format!(
                "gh did not answer within {} seconds; this part of the live look did not succeed",
                timeout.as_secs()
            ));
        }
    };
    if !output.status.success() {
        let detail = String::from_utf8_lossy(if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        });
        let detail = detail.trim();
        let detail = if detail.chars().count() > 300 {
            detail.chars().take(300).collect::<String>()
        } else {
            detail.to_string()
        };
        let code = output.status.code().unwrap_or(1);
        let reason = if detail.is_empty() {
            format!("gh exited with code {code}")
        } else {
            format!("gh exited with code {code}: {detail}")
        };
        return Err(reason);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const NOT_FOUND: &str =
    "the gh CLI was not found; this part of the live look did not succeed. Install gh and sign in with 'gh auth login'";

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct FakeGh {
        login: Result<String, String>,
        own: Result<Vec<Repo>, String>,
        other: Result<Vec<Repo>, String>,
        own_calls: Cell<usize>,
        other_calls: Cell<usize>,
    }

    impl FakeGh {
        fn new(
            login: Result<&str, String>,
            own: Result<Vec<Repo>, String>,
            other: Result<Vec<Repo>, String>,
        ) -> Self {
            Self {
                login: login.map(|login| login.to_string()),
                own,
                other,
                own_calls: Cell::new(0),
                other_calls: Cell::new(0),
            }
        }
    }

    impl GhApi for FakeGh {
        fn authenticated_login(&self) -> Result<String, String> {
            self.login.clone()
        }

        fn own_account_repositories(&self) -> Result<Vec<Repo>, String> {
            self.own_calls.set(self.own_calls.get() + 1);
            self.own.clone()
        }

        fn owner_repositories(&self, owner: &str) -> Result<Vec<Repo>, String> {
            assert!(!owner.is_empty());
            self.other_calls.set(self.other_calls.get() + 1);
            self.other.clone()
        }
    }

    fn repo(full_name: &str, visibility: &str) -> Repo {
        Repo {
            full_name: full_name.to_string(),
            visibility: visibility.to_string(),
        }
    }

    #[test]
    fn the_own_account_counts_private_repositories_the_credential_sees() {
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![
                repo("andre-goldmann/knowledge", "private"),
                repo("andre-goldmann/analog", "public"),
            ]),
            Ok(vec![repo("other/none", "public")]),
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        assert_eq!(
            part,
            LookPart::Succeeded {
                found: vec![
                    "andre-goldmann/knowledge (private)".to_string(),
                    "andre-goldmann/analog (public)".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            }
        );
        assert_eq!(gh.own_calls.get(), 1);
        assert_eq!(gh.other_calls.get(), 0);
    }

    #[test]
    fn the_owner_match_ignores_case() {
        let gh = FakeGh::new(
            Ok("Andre-Goldmann"),
            Ok(vec![repo("andre-goldmann/knowledge", "private")]),
            Ok(Vec::new()),
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        assert!(matches!(part, LookPart::Succeeded { .. }));
        assert_eq!(gh.own_calls.get(), 1);
    }

    #[test]
    fn another_owner_gathers_public_repositories_and_notes_private_not_checked() {
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/knowledge", "private")]),
            Ok(vec![repo("octocat/hello-world", "public")]),
        );
        let part = own_repositories_part("octocat", &gh);
        assert_eq!(
            part,
            LookPart::Succeeded {
                found: vec!["octocat/hello-world (public)".to_string()],
                not_found: Vec::new(),
                notes: vec!["private own repositories were not checked".to_string()],
            }
        );
        assert_eq!(gh.own_calls.get(), 0);
        assert_eq!(gh.other_calls.get(), 1);
    }

    #[test]
    fn a_failing_credential_makes_the_part_not_succeeded() {
        let login_failed = FakeGh::new(
            Err("the gh CLI was not found".into()),
            Ok(Vec::new()),
            Ok(Vec::new()),
        );
        assert_eq!(
            own_repositories_part("andre-goldmann", &login_failed),
            LookPart::not_succeeded("the gh CLI was not found")
        );
        let repos_failed = FakeGh::new(
            Ok("andre-goldmann"),
            Err("gh exited with code 1".into()),
            Err("gh exited with code 1".into()),
        );
        assert_eq!(
            own_repositories_part("andre-goldmann", &repos_failed),
            LookPart::not_succeeded("gh exited with code 1")
        );
    }

    #[test]
    fn repo_lines_parse_from_tsv() {
        let repos = parse_repos("andre-goldmann/knowledge\tprivate\n\noctocat/hello-world\tpublic\n");
        assert_eq!(
            repos,
            vec![
                repo("andre-goldmann/knowledge", "private"),
                repo("octocat/hello-world", "public"),
            ]
        );
    }

    #[test]
    #[ignore = "runs the real gh CLI against github.com"]
    fn the_real_gh_cli_gathers_the_default_owner() {
        let cli = GhCli {
            timeout: Duration::from_secs(120),
        };
        let part = own_repositories_part("andre-goldmann", &cli);
        match part {
            LookPart::Succeeded { found, .. } => {
                assert!(found
                    .iter()
                    .any(|line| line.contains("andre-goldmann/medium-md-knowledge-graph-rust")));
            }
            other => panic!("own repositories did not succeed: {other:?}"),
        }
    }
}
