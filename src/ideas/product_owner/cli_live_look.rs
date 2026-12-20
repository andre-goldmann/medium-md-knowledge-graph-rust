//! The live look the pass gathers through the installed CLIs: `gh` for the
//! GitHub API, `host` for domains, and Brave and z.ai web search with Grok
//! fallback for the web. Every sub-lookup failure becomes a note the
//! standing states; a part whose sub-lookups all failed is recorded as not
//! succeeded. The look only reads: it never creates a repository.

use super::artifacts;
use super::gh_api::{GhApi, GhCli, Repo};
use super::indexed_web::IndexedWebLook;
use super::live_look::{GatherContext, LiveLook, LiveLookOutcome, LookPart};
use super::report::ReportIdea;
use super::web_search::WebFindings;
use super::domain_lookup::{DomainLookup, DomainProbeOutcome, HostLookup};
use crate::settings::Settings;

const NOT_CHECKED_NOTE: &str = "private own repositories were not checked";

pub struct CliLiveLook {
    cli: GhCli,
    dns: HostLookup,
    web: IndexedWebLook,
}

impl CliLiveLook {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            cli: GhCli::from_settings(settings),
            dns: HostLookup,
            web: IndexedWebLook::from_settings(settings),
        }
    }
}

impl LiveLook for CliLiveLook {
    fn gather(
        &mut self,
        idea: &ReportIdea,
        owner: &str,
        context: GatherContext<'_>,
    ) -> LiveLookOutcome {
        let (web, web_notes) = self.web.look(idea, context.agent, context.client);
        let repo_name_search = self
            .cli
            .search_repositories(&format!("{} in:name", idea.name));
        let topic_search = self.cli.search_repositories(idea.name.trim());
        let domains = self.dns.probe(&artifacts::slug(&idea.name));
        LiveLookOutcome {
            own_repositories: own_repositories_part(owner, &self.cli),
            public_projects: public_projects_part(&topic_search, &web, &web_notes),
            taken_names: taken_names_part(
                &idea.name,
                &repo_name_search,
                &domains,
                &web,
                &web_notes,
            ),
            covered_premises: covered_premises_part(&web, &web_notes),
        }
    }
}

pub fn own_repositories_part(owner: &str, gh: &dyn GhApi) -> LookPart {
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
                private_checked_notes(&repos, gh)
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

/// The own account's private repositories were checked when the list shows
/// one, or when the token's reported scopes include `repo`. A token that
/// reports scopes without `repo` cannot see private repositories.
fn private_checked_notes(repos: &[Repo], gh: &dyn GhApi) -> Vec<String> {
    if repos
        .iter()
        .any(|repo| repo.visibility.eq_ignore_ascii_case("private"))
    {
        return Vec::new();
    }
    match gh.token_scopes() {
        Some(scopes) if !scopes.split(',').any(|scope| scope.trim() == "repo") => {
            vec![NOT_CHECKED_NOTE.to_string()]
        }
        _ => Vec::new(),
    }
}

pub fn public_projects_part(
    topic_search: &Result<Vec<Repo>, String>,
    web: &Result<WebFindings, String>,
    web_notes: &[String],
) -> LookPart {
    let open_source = match topic_search {
        Ok(repos) => SubResult {
            found: repos.iter().map(open_source_line).collect(),
            missed: if repos.is_empty() {
                vec!["open-source projects: not found".to_string()]
            } else {
                Vec::new()
            },
            note: None,
        },
        Err(reason) => failed_sub("open-source repositories were not checked", reason),
    };
    let on_the_web = match web {
        Ok(findings) => SubResult {
            found: findings
                .public_projects
                .iter()
                .map(web_project_line)
                .collect(),
            missed: if findings.public_projects.is_empty() {
                vec!["public projects on the web: not found".to_string()]
            } else {
                Vec::new()
            },
            note: None,
        },
        Err(reason) => failed_sub("the web search did not succeed", reason),
    };
    let mut part = part_from_subs(vec![open_source, on_the_web]);
    append_web_notes(&mut part, web_notes);
    part
}

pub fn taken_names_part(
    idea_name: &str,
    repo_name_search: &Result<Vec<Repo>, String>,
    domains: &Result<DomainProbeOutcome, String>,
    web: &Result<WebFindings, String>,
    web_notes: &[String],
) -> LookPart {
    let wanted = artifacts::slug(idea_name);
    let github = match repo_name_search {
        Ok(repos) => {
            let matches: Vec<&Repo> = repos
                .iter()
                .filter(|repo| artifacts::slug(repo.short_name()) == wanted)
                .collect();
            SubResult {
                found: matches
                    .iter()
                    .map(|repo| format!("GitHub repository '{}'", repo.full_name))
                    .collect(),
                missed: if matches.is_empty() {
                    vec![format!("GitHub repository name '{idea_name}': not found")]
                } else {
                    Vec::new()
                },
                note: None,
            }
        }
        Err(reason) => failed_sub("GitHub repository names were not checked", reason),
    };
    let dns = match domains {
        Ok(outcome) => {
            let note = if outcome.probe_notes.is_empty() {
                None
            } else {
                Some(outcome.probe_notes.join("; "))
            };
            let missed = if outcome.taken.is_empty() && outcome.probe_notes.is_empty() {
                vec![format!("domain '{wanted}' at any ending probed: not found")]
            } else {
                Vec::new()
            };
            SubResult {
                found: outcome
                    .taken
                    .iter()
                    .map(|domain| format!("domain '{domain}' resolves"))
                    .collect(),
                missed,
                note,
            }
        }
        Err(reason) => failed_sub("domains were not checked", reason),
    };
    let on_the_web = match web {
        Ok(findings) => SubResult {
            found: findings
                .product_names
                .iter()
                .map(web_name_line)
                .collect(),
            missed: if findings.product_names.is_empty() {
                vec![format!("product name '{idea_name}': not found")]
            } else {
                Vec::new()
            },
            note: None,
        },
        Err(reason) => failed_sub("product names on the web were not checked", reason),
    };
    let mut part = part_from_subs(vec![github, dns, on_the_web]);
    append_web_notes(&mut part, web_notes);
    part
}

pub fn covered_premises_part(
    web: &Result<WebFindings, String>,
    web_notes: &[String],
) -> LookPart {
    let findings = match web {
        Ok(findings) => findings,
        Err(reason) => return LookPart::not_succeeded(reason),
    };
    let found = findings
        .covered_premises
        .iter()
        .map(web_premise_line)
        .collect();
    let not_found = if findings.covered_premises.is_empty() {
        vec!["covered premises: not found".to_string()]
    } else {
        Vec::new()
    };
    LookPart::Succeeded {
        found,
        not_found,
        notes: web_notes.to_vec(),
    }
}

fn web_project_line(project: &super::web_search::WebProject) -> String {
    let mut line = format!(
        "project or product '{}' ({}) — {}",
        project.name, project.url, project.note
    );
    if !project.excerpt.is_empty() {
        line.push_str("; page excerpt: ");
        line.push_str(&project.excerpt);
    }
    line
}

fn web_name_line(name: &super::web_search::WebName) -> String {
    let mut line = format!("product name '{}' in use ({})", name.name, name.url);
    if !name.excerpt.is_empty() {
        line.push_str("; page excerpt: ");
        line.push_str(&name.excerpt);
    }
    line
}

fn web_premise_line(premise: &super::web_search::WebPremise) -> String {
    let mut line = format!(
        "premise '{}' is provided by '{}' ({})",
        premise.premise, premise.provided_by, premise.url
    );
    if !premise.excerpt.is_empty() {
        line.push_str("; page excerpt: ");
        line.push_str(&premise.excerpt);
    }
    line
}

fn append_web_notes(part: &mut LookPart, web_notes: &[String]) {
    if let LookPart::Succeeded { notes, .. } = part {
        notes.extend(web_notes.iter().cloned());
    }
}

fn open_source_line(repo: &Repo) -> String {
    let description = repo.description.trim();
    if description.is_empty() {
        format!("open-source project '{}'", repo.full_name)
    } else {
        format!("open-source project '{}' — {description}", repo.full_name)
    }
}

struct SubResult {
    found: Vec<String>,
    missed: Vec<String>,
    note: Option<String>,
}

fn failed_sub(label: &str, reason: &str) -> SubResult {
    SubResult {
        found: Vec::new(),
        missed: Vec::new(),
        note: Some(format!("{label}: {reason}")),
    }
}

fn part_from_subs(subs: Vec<SubResult>) -> LookPart {
    if subs.iter().all(|sub| sub.note.is_some()) {
        let reasons = subs
            .iter()
            .filter_map(|sub| sub.note.as_ref())
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        return LookPart::not_succeeded(&reasons);
    }
    LookPart::Succeeded {
        found: subs
            .iter()
            .flat_map(|sub| sub.found.iter().cloned())
            .collect(),
        not_found: subs
            .iter()
            .flat_map(|sub| sub.missed.iter().cloned())
            .collect(),
        notes: subs.into_iter().filter_map(|sub| sub.note).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::product_owner::web_search::{WebName, WebPremise, WebProject};
    use std::cell::Cell;

    struct FakeGh {
        login: Result<String, String>,
        own: Result<Vec<Repo>, String>,
        other: Result<Vec<Repo>, String>,
        search: Result<Vec<Repo>, String>,
        scopes: Option<String>,
        own_calls: Cell<usize>,
        other_calls: Cell<usize>,
    }

    impl FakeGh {
        fn new(
            login: Result<&str, String>,
            own: Result<Vec<Repo>, String>,
            other: Result<Vec<Repo>, String>,
            search: Result<Vec<Repo>, String>,
            scopes: Option<&str>,
        ) -> Self {
            Self {
                login: login.map(|login| login.to_string()),
                own,
                other,
                search,
                scopes: scopes.map(str::to_string),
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

        fn search_repositories(&self, _query: &str) -> Result<Vec<Repo>, String> {
            self.search.clone()
        }

        fn token_scopes(&self) -> Option<String> {
            self.scopes.clone()
        }
    }

    fn repo(full_name: &str, visibility: &str, description: &str) -> Repo {
        Repo {
            full_name: full_name.to_string(),
            visibility: visibility.to_string(),
            description: description.to_string(),
        }
    }

    fn findings() -> WebFindings {
        WebFindings {
            public_projects: vec![WebProject {
                name: "Regal".into(),
                url: "https://regal.example".into(),
                note: "catalogs home libraries".into(),
                excerpt: String::new(),
            }],
            product_names: vec![WebName {
                name: "Shelf".into(),
                url: "https://shelf.example".into(),
                excerpt: String::new(),
            }],
            covered_premises: vec![WebPremise {
                premise: "barcode scanning".into(),
                provided_by: "ZXing".into(),
                url: "https://zxing.example".into(),
                excerpt: String::new(),
            }],
        }
    }

    #[test]
    fn the_own_account_counts_private_repositories_the_credential_sees() {
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![
                repo("andre-goldmann/knowledge", "private", ""),
                repo("andre-goldmann/analog", "public", ""),
            ]),
            Ok(vec![repo("other/none", "public", "")]),
            Ok(Vec::new()),
            Some("gist, repo"),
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
    fn another_owner_gathers_public_repositories_and_notes_private_not_checked() {
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/knowledge", "private", "")]),
            Ok(vec![repo("octocat/hello-world", "public", "")]),
            Ok(Vec::new()),
            Some("gist, repo"),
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
    fn an_own_account_without_private_visibility_is_noted_as_not_checked() {
        // No private repository in the list and a token without the repo
        // scope: private own repositories were not checked.
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/analog", "public", "")]),
            Ok(Vec::new()),
            Ok(Vec::new()),
            Some("gist, read:org"),
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        let payload = part.to_payload().to_string();
        assert!(payload.contains("private own repositories were not checked"));

        // The repo scope in the scopes means private ones were checked.
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/analog", "public", "")]),
            Ok(Vec::new()),
            Ok(Vec::new()),
            Some("gist, repo"),
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        assert!(!part
            .to_payload()
            .to_string()
            .contains("private own repositories were not checked"));

        // Unreported scopes leave the list as the evidence.
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/analog", "public", "")]),
            Ok(Vec::new()),
            Ok(Vec::new()),
            None,
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        assert!(!part
            .to_payload()
            .to_string()
            .contains("private own repositories were not checked"));

        // A private repository in the list was seen, whatever the scopes say.
        let gh = FakeGh::new(
            Ok("andre-goldmann"),
            Ok(vec![repo("andre-goldmann/knowledge", "private", "")]),
            Ok(Vec::new()),
            Ok(Vec::new()),
            Some("gist"),
        );
        let part = own_repositories_part("andre-goldmann", &gh);
        assert!(!part
            .to_payload()
            .to_string()
            .contains("private own repositories were not checked"));
    }

    #[test]
    fn public_projects_take_open_source_and_web_finds_and_note_a_failed_web_search() {
        let gh_repos = Ok(vec![
            repo(
                "acme/microservice-impact-map",
                "public",
                "Maps the impact of API changes",
            ),
            repo("acme/quiet", "public", ""),
        ]);
        let web = Ok(findings());
        let part = public_projects_part(&gh_repos, &web, &[]);
        assert_eq!(
            part,
            LookPart::Succeeded {
                found: vec![
                    "open-source project 'acme/microservice-impact-map' — Maps the impact of API changes".to_string(),
                    "open-source project 'acme/quiet'".to_string(),
                    "project or product 'Regal' (https://regal.example) — catalogs home libraries".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            }
        );
        let web_failed = Err("the web search exited with code 1".to_string());
        let part = public_projects_part(&gh_repos, &web_failed, &[]);
        assert!(matches!(part, LookPart::Succeeded { .. }));
        assert!(part.to_payload().to_string().contains("the web search did not succeed"));
        let both_failed = public_projects_part(
            &Err("gh exited with code 1".to_string()),
            &web_failed,
            &[],
        );
        assert!(matches!(both_failed, LookPart::NotSucceeded { .. }));

        let missed = public_projects_part(&Ok(Vec::new()), &Ok(WebFindings::default()), &[]);
        assert_eq!(
            missed,
            LookPart::Succeeded {
                found: Vec::new(),
                not_found: vec![
                    "open-source projects: not found".to_string(),
                    "public projects on the web: not found".to_string(),
                ],
                notes: Vec::new(),
            }
        );
    }

    #[test]
    fn taken_names_match_a_normalized_repository_name_a_domain_and_a_product() {
        let search = Ok(vec![
            repo("dgahagan/shelf", "public", "A home library catalog"),
            repo("acme/shelf-app", "public", ""),
            repo("acme/other", "public", ""),
        ]);
        let domains = Ok(DomainProbeOutcome {
            taken: vec!["shelf.com".to_string()],
            probe_notes: Vec::new(),
        });
        let web = Ok(findings());
        let part = taken_names_part("Shelf", &search, &domains, &web, &[]);
        assert_eq!(
            part,
            LookPart::Succeeded {
                found: vec![
                    "GitHub repository 'dgahagan/shelf'".to_string(),
                    "domain 'shelf.com' resolves".to_string(),
                    "product name 'Shelf' in use (https://shelf.example)".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            }
        );
        // A multi-word name matches hyphenated repository names.
        let search = Ok(vec![repo("acme/microservice-impact-map", "public", "")]);
        let part = taken_names_part(
            "Microservice Impact Map",
            &search,
            &Ok(DomainProbeOutcome {
                taken: Vec::new(),
                probe_notes: Vec::new(),
            }),
            &Ok(WebFindings::default()),
            &[],
        );
        assert!(part.to_payload().to_string().contains("GitHub repository 'acme/microservice-impact-map'"));
        assert!(part.to_payload().to_string().contains("domain 'microservice-impact-map' at any ending probed: not found"));
        assert!(part.to_payload().to_string().contains("product name 'Microservice Impact Map': not found"));
    }

    #[test]
    fn a_taken_name_part_with_every_sub_failed_is_not_succeeded() {
        let part = taken_names_part(
            "Shelf",
            &Err("gh exited with code 1".to_string()),
            &Err("the host CLI could not reach a resolver".to_string()),
            &Err("the web search exited with code 1".to_string()),
            &[],
        );
        match part {
            LookPart::NotSucceeded { reason } => {
                assert!(reason.contains("GitHub repository names were not checked"));
                assert!(reason.contains("domains were not checked"));
                assert!(reason.contains("product names on the web were not checked"));
            }
            other => panic!("expected NotSucceeded, got {other:?}"),
        }
    }

    #[test]
    fn web_finds_carry_excerpts_and_failed_reads_become_notes() {
        let web = Ok(WebFindings {
            public_projects: vec![WebProject {
                name: "Regal".into(),
                url: "https://regal.example".into(),
                note: "note".into(),
                excerpt: "libraries on the page".into(),
            }],
            product_names: Vec::new(),
            covered_premises: Vec::new(),
        });
        let part = public_projects_part(&Ok(Vec::new()), &web, &["web-reader for 'https://x.example': timeout".into()]);
        let text = part.to_payload().to_string();
        assert!(text.contains("page excerpt: libraries on the page"));
        assert!(text.contains("web-reader for 'https://x.example'"));
    }

    #[test]
    fn covered_premises_cite_their_provider_and_a_miss_is_not_found() {
        let part = covered_premises_part(&Ok(findings()), &[]);
        assert_eq!(
            part,
            LookPart::Succeeded {
                found: vec![
                    "premise 'barcode scanning' is provided by 'ZXing' (https://zxing.example)"
                        .to_string()
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            }
        );
        let miss = covered_premises_part(&Ok(WebFindings::default()), &[]);
        assert_eq!(
            miss,
            LookPart::Succeeded {
                found: Vec::new(),
                not_found: vec!["covered premises: not found".to_string()],
                notes: Vec::new(),
            }
        );
        let failed = covered_premises_part(&Err("the web search exited with code 1".to_string()), &[]);
        assert!(matches!(failed, LookPart::NotSucceeded { .. }));
    }
}
