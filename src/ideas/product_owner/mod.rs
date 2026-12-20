//! The product owner pass: one Idea named under the current Idea report's
//! Ideas heading — a Single-article Idea or a Combination — is asked of one
//! Agent and written up as a German project description and a German
//! backlog, remembered in the analyzed-idea memory. The pass does not
//! create a repository.

use std::fs;
use std::path::Path;

use crate::settings::Settings;

use super::artifacts as run_artifacts;
use super::client::{self, ModelClient};
use super::history;

pub mod artifacts;
mod brave_api;
mod brave_place;
mod cli_live_look;
mod exa_api;
mod firecrawl_api;
mod tavily_api;
mod domain_lookup;
mod gh_api;
mod http_retry;
mod idea_queries;
mod indexed_web;
mod live_look;
mod markdowner_secrets;
pub mod memory;
mod model;
mod prompts;
mod report;
mod web_classifier;
mod web_hits;
mod web_search;
mod zai_api;

pub use cli_live_look::CliLiveLook;
pub use live_look::{LiveLook, LiveLookOutcome, LookPart};
pub use memory::AnalyzedIdea;
pub use report::{IdeaKind, ParsedReport, ReportIdea};

pub struct PassRequest<'a> {
    pub agent: &'a str,
    pub idea: &'a str,
    /// The GitHub owner whose own repositories the live look gathers;
    /// empty names the default owner.
    pub owner: &'a str,
}

/// The owner is `andre-goldmann` unless the pass names another.
pub const DEFAULT_OWNER: &str = "andre-goldmann";

const NOT_ASKED: &str = "Nothing was written and the Agent was not asked.";

/// The match is the Idea's name, case-insensitive — Unicode case, so a name
/// with umlauts matches in any casing.
fn names_match(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

pub fn run_pass(
    settings: &Settings,
    request: &PassRequest,
    client: &mut dyn ModelClient,
    live_look: &mut dyn LiveLook,
) -> Result<u8, String> {
    let output_dir = settings.ideas.output_dir.clone();
    super::reject_output_dir(
        &output_dir,
        &settings.paths.articles_dir,
        settings.paths.library_home.as_deref(),
    )?;
    memory::with_output_lock(&output_dir, || {
        run_pass_locked(settings, request, client, live_look)
    })
}

fn run_pass_locked(
    settings: &Settings,
    request: &PassRequest,
    client: &mut dyn ModelClient,
    live_look: &mut dyn LiveLook,
) -> Result<u8, String> {
    let output_dir = settings.ideas.output_dir.clone();
    let agent = client::validate_agent_for("product owner pass", NOT_ASKED, request.agent)?;
    let report_text = read_report(&output_dir)?;
    let parsed = report::parse_report(&report_text);
    let idea = resolve_idea(&parsed, &output_dir, request.idea)?;
    let owner = resolve_owner(request.owner);
    let mut analyzed = memory::load(&output_dir).map_err(|err| format!("{err} {NOT_ASKED}"))?;
    let look = live_look.gather(
        idea,
        &owner,
        live_look::GatherContext {
            agent: &agent,
            client,
        },
    );
    let system = prompts::system_prompt();
    let user = prompts::user_payload(client::agent_label(&agent), idea, &look, &analyzed);
    let response = client.complete(&agent, &system, &user)?;
    let parsed_response = model::parse_response(&response).map_err(|err| {
        format!("The Agent's response could not be used: {err}. Nothing was written.")
    })?;
    let dir = pair_dir_for(&output_dir, &idea.name, &analyzed);
    let artifact_dir = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    fs::create_dir_all(&dir)
        .map_err(|err| format!("failed to create '{}': {err}", dir.display()))?;
    fs::write(
        artifacts::description_path(&dir),
        &parsed_response.project_description,
    )
    .map_err(|err| {
        format!(
            "failed to write '{}': {err}",
            artifacts::description_path(&dir).display()
        )
    })?;
    fs::write(artifacts::backlog_path(&dir), &parsed_response.backlog).map_err(|err| {
        format!(
            "failed to write '{}': {err}",
            artifacts::backlog_path(&dir).display()
        )
    })?;
    memory::upsert(
        &mut analyzed,
        &idea.name,
        &parsed_response.standing,
        artifact_dir,
    );
    memory::store(&output_dir, &analyzed)?;
    let failed = look.not_succeeded_parts();
    if failed.is_empty() {
        println!("Live look: every part succeeded.");
    } else {
        let named = failed
            .iter()
            .map(|name| live_look::label(name))
            .collect::<Vec<_>>()
            .join(", ");
        println!("Live look not succeeded: {named}.");
    }
    println!(
        "Wrote the project description and the backlog for '{}' ({}); the Agent {} was asked once.",
        idea.name,
        idea.kind.label(),
        client::agent_label(&agent)
    );
    println!(
        "Project description: {}",
        artifacts::description_path(&dir).display()
    );
    println!("Backlog: {}", artifacts::backlog_path(&dir).display());
    println!(
        "Analyzed ideas: {}",
        artifacts::analyzed_path(&output_dir).display()
    );
    Ok(0)
}

/// One pair directory per Idea. Two different remembered Ideas whose names
/// slug to the same directory get a stable suffix, so a pass on one never
/// replaces the other's pair.
fn pair_dir_for(
    output_dir: &Path,
    idea_name: &str,
    analyzed: &[memory::AnalyzedIdea],
) -> std::path::PathBuf {
    if let Some(entry) = analyzed
        .iter()
        .find(|entry| names_match(&entry.name, idea_name))
    {
        if let Some(ref dir_name) = entry.artifact_dir {
            return output_dir.join(artifacts::PAIR_DIR_NAME).join(dir_name);
        }
    }
    let base = artifacts::pair_dir(output_dir, idea_name);
    let collides = analyzed.iter().any(|entry| {
        !names_match(&entry.name, idea_name)
            && artifacts::pair_dir(output_dir, &entry.name) == base
    });
    if !collides {
        return base;
    }
    use sha2::Digest;
    let digest = sha2::Sha256::digest(idea_name.to_lowercase().as_bytes());
    let suffix: String = digest.iter().take(3).map(|byte| format!("{byte:02x}")).collect();
    base.with_file_name(format!(
        "{}-{suffix}",
        base.file_name().unwrap_or_default().to_string_lossy()
    ))
}

fn resolve_owner(owner: &str) -> String {
    let owner = owner.trim();
    if owner.is_empty() {
        DEFAULT_OWNER.to_string()
    } else {
        owner.to_string()
    }
}

fn read_report(output_dir: &Path) -> Result<String, String> {
    let path = run_artifacts::report_path(output_dir);
    fs::read_to_string(&path).map_err(|_| {
        format!(
            "No Idea report found at '{}'. Run 'knowledge ideas' first. {NOT_ASKED}",
            path.display()
        )
    })
}

fn resolve_idea<'a>(
    parsed: &'a ParsedReport,
    output_dir: &Path,
    name: &str,
) -> Result<&'a ReportIdea, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(format!(
            "The pass needs an Idea: pass --idea with the name of a published heading. {NOT_ASKED}"
        ));
    }
    let matches: Vec<&ReportIdea> = parsed
        .ideas
        .iter()
        .filter(|idea| names_match(&idea.name, name))
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        0 => {
            if parsed
                .dropped_names
                .iter()
                .any(|dropped| names_match(dropped, name))
            {
                return Err(format!(
                    "The Idea '{name}' is under Dropped Ideas in the current Idea report; a dropped name was never published. {NOT_ASKED}"
                ));
            }
            let history = history::load_history(output_dir);
            if history
                .iter()
                .any(|entry| names_match(&entry.name, name))
            {
                return Err(format!(
                    "The name '{name}' appears only in the Idea history, not as a published heading in the current Idea report. {NOT_ASKED}"
                ));
            }
            Err(format!(
                "The Idea '{name}' is not a published heading in the current Idea report. {NOT_ASKED}"
            ))
        }
        _ => Err(format!(
            "The name '{name}' matches more than one published heading in the current Idea report. {NOT_ASKED}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::model::Idea;
    use crate::ideas::report::{render_report, ReportData};

    const RESPONSE: &str = r##"{"project_description":"# Projektbeschreibung: Shelf\n\n## Problem\nNotizen gehen verloren.\n\n## Ansatz\nEin Regal.\n\n## Beurteilung\nDie Live-Recherche war nicht erfolgreich: eigene Repositories, öffentliche Projekte, vergebene Namen und abgedeckte Prämissen wurden nicht geprüft. Die Idee wird nicht als neu bezeichnet.","standing":"Die Live-Recherche war nicht erfolgreich; die Idee wird nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Nutzer möchte ich Notizen ablegen, damit nichts verloren geht.\n\nAkzeptanzkriterien:\n- Notizen sind auffindbar."}"##;

    const RESPONSE_TWO: &str = r##"{"project_description":"# Projektbeschreibung: Shelf — zweite Fassung\n\n## Problem\nNotizen gehen verloren.\n\n## Ansatz\nEin stableres Regal.\n\n## Beurteilung\nZweite Fassung; die Idee wird weiterhin nicht als neu bezeichnet.","standing":"Zweite Fassung; die Idee wird weiterhin nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Nutzer möchte ich Notizen ablegen, damit nichts verloren geht.\n\nAkzeptanzkriterien:\n- Notizen sind auffindbar."}"##;

    const RESPONSE_PAIR_TOOL: &str = r##"{"project_description":"# Projektbeschreibung: Pair Tool\n\n## Problem\nZwei Werkzeuge.\n\n## Ansatz\nEin Paar.\n\n## Beurteilung\nÜberschneidung mit Shelf: dieselbe Zielgruppe. Die Idee wird nicht als neu bezeichnet.","standing":"Überschneidung mit Shelf; die Idee wird nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Entwickler möchte ich paaren, damit nichts doppelt gebaut wird.\n\nAkzeptanzkriterien:\n- Paare sind sichtbar."}"##;

    struct FakeClient {
        calls: usize,
        body: String,
        agent: String,
        system: String,
        user: String,
    }

    impl ModelClient for FakeClient {
        fn complete(&mut self, agent: &str, system: &str, user: &str) -> Result<String, String> {
            self.calls += 1;
            self.agent = agent.to_string();
            self.system = system.to_string();
            self.user = user.to_string();
            Ok(self.body.clone())
        }
    }

    struct FakeLiveLook {
        gathered: usize,
        last_name: Option<String>,
        last_owner: Option<String>,
        outcome: LiveLookOutcome,
    }

    impl LiveLook for FakeLiveLook {
        fn gather(
            &mut self,
            idea: &ReportIdea,
            owner: &str,
            _context: live_look::GatherContext<'_>,
        ) -> LiveLookOutcome {
            self.gathered += 1;
            self.last_name = Some(idea.name.clone());
            self.last_owner = Some(owner.to_string());
            self.outcome.clone()
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("kg-pass-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn fixture_idea(name: &str, articles: &[&str]) -> Idea {
        Idea {
            name: name.to_string(),
            pitch: "A pitch".into(),
            problem: "A problem".into(),
            solution: "A solution".into(),
            building_blocks: vec![],
            target_group: "T".into(),
            monetization: "M".into(),
            mvp_scope: "V".into(),
            effort: "E".into(),
            rating: 4,
            rating_rationale: "R".into(),
            articles: articles.iter().map(|path| path.to_string()).collect(),
            platform_fit: String::new(),
            pair_evidence: vec![],
            builds_on: String::new(),
        }
    }

    fn write_report(output: &std::path::Path, ideas: &[Idea], dropped: &[(String, String)]) {
        let text = render_report(&ReportData {
            agent: "Grok",
            articles: vec![
                ("a.md".into(), "Alpha".into()),
                ("b.md".into(), "Beta".into()),
            ],
            published: ideas,
            dropped,
            rejected_blocks: &[],
            removed_articles: &[],
            filter_hits: &[],
            excluded_articles: vec![],
            outside_articles: vec![],
            max_ideas: 15,
            over_cap: 0,
        });
        fs::create_dir_all(output).unwrap();
        fs::write(run_artifacts::report_path(output), text).unwrap();
    }

    fn settings_for(root: &std::path::Path) -> Settings {
        let mut settings = Settings::default();
        settings.paths.articles_dir = root.join("articles");
        settings.paths.database_path = root.join("knowledge.db");
        settings.ideas.output_dir = root.join("out");
        settings
    }

    fn fresh_client(body: &str) -> FakeClient {
        FakeClient {
            calls: 0,
            body: body.to_string(),
            agent: String::new(),
            system: String::new(),
            user: String::new(),
        }
    }

    fn fresh_look() -> FakeLiveLook {
        FakeLiveLook {
            gathered: 0,
            last_name: None,
            last_owner: None,
            outcome: LiveLookOutcome::all_not_succeeded("the stand-in live look did not succeed"),
        }
    }

    fn run(
        settings: &Settings,
        agent: &str,
        idea: &str,
        owner: &str,
        client: &mut FakeClient,
        look: &mut FakeLiveLook,
    ) -> Result<u8, String> {
        run_pass(
            settings,
            &PassRequest {
                agent,
                idea,
                owner,
            },
            client,
            look,
        )
    }

    #[test]
    fn a_published_single_article_idea_gets_its_pair_and_a_memory_entry() {
        let root = scratch("single");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        fs::create_dir_all(&settings.paths.articles_dir).unwrap();
        fs::write(
            settings.paths.articles_dir.join("a.md"),
            "# Alpha\n\nAlpha body text.\n",
        )
        .unwrap();
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let code = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(client.calls, 1);
        assert_eq!(look.gathered, 1);
        assert_eq!(look.last_name.as_deref(), Some("Shelf"));
        let dir = artifacts::pair_dir(output, "Shelf");
        let description = fs::read_to_string(artifacts::description_path(&dir)).unwrap();
        assert!(description.starts_with("# Projektbeschreibung: Shelf"));
        assert!(description.contains("## Beurteilung"));
        let backlog = fs::read_to_string(artifacts::backlog_path(&dir)).unwrap();
        assert!(backlog.contains("### Story 1 (mvp)"));
        assert!(backlog.contains("Als Nutzer möchte ich Notizen ablegen"));
        let memory = memory::load(output).unwrap();
        assert_eq!(memory.len(), 1);
        assert_eq!(memory[0].name, "Shelf");
        assert_eq!(
            memory[0].standing,
            "Die Live-Recherche war nicht erfolgreich; die Idee wird nicht als neu bezeichnet."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_published_combination_is_written_up_the_same_way() {
        let root = scratch("combination");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Pair Tool", &["a.md", "b.md"])], &[]);
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let code = run(&settings, "zai", "Pair Tool", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(client.calls, 1);
        assert_eq!(client.agent, "zai");
        assert!(client.user.contains("\"kind\": \"Combination\""));
        let dir = artifacts::pair_dir(output, "Pair Tool");
        assert!(artifacts::description_path(&dir).is_file());
        assert!(artifacts::backlog_path(&dir).is_file());
        assert_eq!(memory::load(output).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_agent_is_asked_once_and_shown_the_idea_but_no_article_files() {
        let root = scratch("payload");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        let articles = &settings.paths.articles_dir;
        fs::create_dir_all(articles).unwrap();
        fs::write(
            articles.join("a.md"),
            "# Alpha\n\nARTICLE-BODY-MARKER never in the report\n",
        )
        .unwrap();
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(client.calls, 1);
        assert_eq!(client.agent, "grok");
        let user = &client.user;
        assert!(user.contains("### 1. Shelf (Single-article Idea)"));
        assert!(user.contains("Pitch: A pitch"));
        assert!(user.contains("- Alpha (`a.md`)"));
        assert!(!user.contains("ARTICLE-BODY-MARKER"));
        assert!(user.contains("not succeeded"));
        assert!(user.contains("own_repositories"));
        assert!(user.contains("public_projects"));
        assert!(user.contains("taken_names"));
        assert!(user.contains("covered_premises"));
        let system = &client.system;
        assert!(system.contains("Never call the Idea new"));
        assert!(system.contains("did not succeed"));
        assert!(system.contains("three epics and eighteen stories"));
        assert!(system.contains("Stories 1-11 are the MVP"));
        assert!(system.contains("Als … möchte ich …, damit …"));
        assert!(system.contains("the problem, the approach"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unknown_agent_writes_nothing_and_is_not_asked() {
        let root = scratch("agent");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let error = run(&settings, "claude", "Shelf", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("Unknown Agent 'claude'"));
        assert!(error.contains("not asked"));
        assert_eq!(client.calls, 0);
        assert_eq!(look.gathered, 0);
        assert!(!artifacts::pair_dir(output, "Shelf").exists());
        assert!(memory::load(output).unwrap().is_empty());
        let empty = run(&settings, "", "Shelf", "", &mut client, &mut look).unwrap_err();
        assert!(empty.contains("needs an Agent"));
        assert_eq!(client.calls, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_idea_report_writes_nothing_and_is_not_asked() {
        let root = scratch("missing");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let error = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("No Idea report found"));
        assert!(error.contains("not asked"));
        assert_eq!(client.calls, 0);
        assert!(!output.join("analyzed").exists());
        assert!(memory::load(output).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dropped_name_writes_nothing_and_is_not_asked() {
        let root = scratch("dropped");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(
            output,
            &[fixture_idea("Shelf", &["a.md"])],
            &[(
                "Gone".into(),
                "name already in the Idea history (proposed on an earlier run)".into(),
            )],
        );
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let error = run(&settings, "grok", "Gone", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("under Dropped Ideas"));
        assert_eq!(client.calls, 0);
        assert!(memory::load(output).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unpublished_name_writes_nothing_and_is_not_asked() {
        let root = scratch("unpublished");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        run_artifacts::write_json(
            &run_artifacts::history_path(output),
            &serde_json::json!({
                "ideas": [
                    {"name": "History Only", "pitch": "p", "articles": ["a.md"], "building_blocks": []}
                ]
            }),
        )
        .unwrap();
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let history_error =
            run(&settings, "grok", "History Only", "", &mut client, &mut look).unwrap_err();
        assert!(history_error.contains("only in the Idea history"));
        assert!(history_error.contains("not asked"));
        let unknown_error = run(&settings, "grok", "Nothing", "", &mut client, &mut look).unwrap_err();
        assert!(unknown_error.contains("not a published heading"));
        assert!(unknown_error.contains("not asked"));
        let empty_error = run(&settings, "grok", "  ", "", &mut client, &mut look).unwrap_err();
        assert!(empty_error.contains("needs an Idea"));
        assert_eq!(client.calls, 0);
        assert!(!artifacts::pair_dir(output, "Shelf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_match_is_case_insensitive() {
        let root = scratch("case");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let code = run(&settings, "grok", "sHELF", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(look.last_name.as_deref(), Some("Shelf"));
        let dir = artifacts::pair_dir(output, "Shelf");
        assert!(dir.join("project-description.md").is_file());
        assert_eq!(memory::load(output).unwrap()[0].name, "Shelf");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_match_folds_unicode_case() {
        let root = scratch("umlaut");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        let report =
            "## Ideas\n### 1. Überraschung (Single-article Idea)\n\nPitch: x\n";
        fs::create_dir_all(output).unwrap();
        fs::write(run_artifacts::report_path(output), report).unwrap();
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let code = run(&settings, "grok", "überraschung", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(look.last_name.as_deref(), Some("Überraschung"));
        assert_eq!(memory::load(output).unwrap()[0].name, "Überraschung");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_matching_two_published_headings_is_refused() {
        let root = scratch("twin");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        let report = "## Ideas\n### 1. Twin (Combination)\n\nPitch: a\n\n### 2. twin (Single-article Idea)\n\nPitch: b\n";
        fs::create_dir_all(output).unwrap();
        fs::write(run_artifacts::report_path(output), report).unwrap();
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let error = run(&settings, "grok", "Twin", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("more than one published heading"));
        assert_eq!(client.calls, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unusable_analyzed_idea_memory_writes_nothing_and_does_not_ask_the_agent() {
        let root = scratch("unusable-memory");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        fs::write(output.join("analyzed-ideas.json"), "not json").unwrap();
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        let error = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("analyzed-idea memory"), "{error}");
        assert!(error.contains("Nothing was written and the Agent was not asked"));
        assert_eq!(client.calls, 0);
        assert_eq!(look.gathered, 0);
        assert_eq!(
            fs::read_to_string(output.join("analyzed-ideas.json")).unwrap(),
            "not json"
        );
        assert!(!artifacts::pair_dir(output, "Shelf").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unusable_agent_response_writes_nothing() {
        let root = scratch("unusable");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client("I am afraid I cannot do that.");
        let mut look = fresh_look();
        let error = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap_err();
        assert!(error.contains("could not be used"));
        assert_eq!(client.calls, 1);
        assert!(!artifacts::pair_dir(output, "Shelf").exists());
        assert!(memory::load(output).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_ideas_whose_names_slug_alike_keep_separate_pairs() {
        let root = scratch("slug-clash");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(
            output,
            &[fixture_idea("Shelf", &["a.md"]), fixture_idea("Shelf:", &["a.md"])],
            &[],
        );
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        let mut client = fresh_client(RESPONSE_TWO);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf:", "", &mut client, &mut look).unwrap();
        // The first Idea keeps its pair; the second gets its own directory.
        let base = artifacts::pair_dir(output, "Shelf");
        let shelf_description =
            fs::read_to_string(artifacts::description_path(&base)).unwrap();
        assert!(shelf_description.contains("# Projektbeschreibung: Shelf\n"));
        let entries = fs::read_dir(base.parent().unwrap()).unwrap();
        let mut dirs: Vec<_> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        dirs.sort();
        assert_eq!(dirs.len(), 2);
        assert!(dirs[0].starts_with("shelf"));
        assert!(dirs[1].starts_with("shelf"));
        assert_ne!(dirs[0], dirs[1]);
        let second = base.parent().unwrap().join(&dirs.iter().find(|d| **d != "shelf").cloned().unwrap());
        let second_description =
            fs::read_to_string(artifacts::description_path(&second)).unwrap();
        assert!(second_description.contains("# Projektbeschreibung: Shelf — zweite Fassung"));
        // A second pass on the suffixed Idea replaces the same pair again.
        let mut client = fresh_client(RESPONSE_TWO);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf:", "", &mut client, &mut look).unwrap();
        let memory = memory::load(output).unwrap();
        assert_eq!(memory.len(), 2);
        assert!(memory.iter().any(|entry| entry.name == "Shelf"));
        assert!(memory.iter().any(|entry| entry.name == "Shelf:"));
        let dirs_after = fs::read_dir(base.parent().unwrap()).unwrap().count();
        assert_eq!(dirs_after, 2); // both pair directories, and no third
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_pass_on_the_same_idea_replaces_the_pair_and_updates_its_one_standing() {
        let root = scratch("second");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(
            output,
            &[
                fixture_idea("Shelf", &["a.md"]),
                fixture_idea("Pair Tool", &["a.md", "b.md"]),
            ],
            &[],
        );
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        let mut client = fresh_client(RESPONSE_TWO);
        let mut look = fresh_look();
        run(&settings, "grok", "shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(client.calls, 1);
        // The Agent was shown the prior standing of the same analyzed Idea.
        assert!(client
            .user
            .contains("Die Live-Recherche war nicht erfolgreich; die Idee wird nicht als neu bezeichnet."));
        let dir = artifacts::pair_dir(output, "Shelf");
        let description = fs::read_to_string(artifacts::description_path(&dir)).unwrap();
        assert!(description.contains("# Projektbeschreibung: Shelf — zweite Fassung"));
        let backlog = fs::read_to_string(artifacts::backlog_path(&dir)).unwrap();
        assert!(backlog.contains("Als Nutzer möchte ich Notizen ablegen"));
        let memory = memory::load(output).unwrap();
        assert_eq!(memory.len(), 1);
        assert_eq!(memory[0].name, "Shelf");
        assert_eq!(
            memory[0].standing,
            "Zweite Fassung; die Idee wird weiterhin nicht als neu bezeichnet."
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pass_on_a_different_idea_leaves_the_earlier_pair_in_place() {
        let root = scratch("other");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(
            output,
            &[
                fixture_idea("Shelf", &["a.md"]),
                fixture_idea("Pair Tool", &["a.md", "b.md"]),
            ],
            &[],
        );
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        let mut client = fresh_client(RESPONSE_PAIR_TOOL);
        let mut look = fresh_look();
        run(&settings, "grok", "Pair Tool", "", &mut client, &mut look).unwrap();
        // The Agent is shown each analyzed Idea's name and standing, never
        // the other Idea's project description or backlog.
        assert!(client.user.contains("\"name\": \"Shelf\""));
        assert!(client
            .user
            .contains("Die Live-Recherche war nicht erfolgreich; die Idee wird nicht als neu bezeichnet."));
        assert!(!client.user.contains("# Projektbeschreibung: Shelf"));
        assert!(!client.user.contains("Als Nutzer möchte ich Notizen ablegen"));
        assert!(client.system.contains("overlap with an analyzed idea"));
        // The earlier pair is untouched; the new Idea has its own pair.
        let shelf = fs::read_to_string(artifacts::description_path(&artifacts::pair_dir(
            output, "Shelf",
        )))
        .unwrap();
        assert!(shelf.contains("# Projektbeschreibung: Shelf\n"));
        let pair_tool = fs::read_to_string(artifacts::description_path(&artifacts::pair_dir(
            output, "Pair Tool",
        )))
        .unwrap();
        assert!(pair_tool.contains("# Projektbeschreibung: Pair Tool"));
        let memory = memory::load(output).unwrap();
        assert_eq!(memory.len(), 2);
        assert_eq!(memory[0].name, "Shelf");
        assert_eq!(memory[1].name, "Pair Tool");
        // An overlap the Agent cites is part of the new standing.
        assert!(memory[1].standing.contains("Überschneidung mit Shelf"));
        let _ = fs::remove_dir_all(&root);
    }

    const RESPONSE_OWN: &str = r##"{"project_description":"# Projektbeschreibung: Shelf\n\n## Problem\nNotizen gehen verloren.\n\n## Ansatz\nEin Regal.\n\n## Beurteilung\nEigenes Repository andre-goldmann/knowledge (privat) bereits vorhanden; öffentliche Projekte wurden nicht geprüft. Die Idee wird nicht als neu bezeichnet.","standing":"Eigenes Repository geprüft, öffentliche Projekte nicht; die Idee wird nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Nutzer möchte ich Notizen ablegen, damit nichts verloren geht.\n\nAkzeptanzkriterien:\n- Notizen sind auffindbar."}"##;

    const RESPONSE_OTHER_OWNER: &str = r##"{"project_description":"# Projektbeschreibung: Shelf\n\n## Problem\nNotizen gehen verloren.\n\n## Ansatz\nEin Regal.\n\n## Beurteilung\nÖffentliche Repositories von octocat wurden geprüft; private eigene Repositories wurden nicht geprüft. Die Idee wird nicht als neu bezeichnet.","standing":"Private eigene Repositories wurden nicht geprüft; die Idee wird nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Nutzer möchte ich Notizen ablegen, damit nichts verloren geht.\n\nAkzeptanzkriterien:\n- Notizen sind auffindbar."}"##;

    const RESPONSE_LIVE: &str = r##"{"project_description":"# Projektbeschreibung: Shelf\n\n## Problem\nNotizen gehen verloren.\n\n## Ansatz\nEin Regal.\n\n## Beurteilung\nDas Projekt 'Regal' (https://regal.example) macht bereits dasselbe; der Name 'Shelf' ist als GitHub-Repository dgahagan/shelf, als Produkt und als Domain shelf.com vergeben; das Scannen von Barcodes ist durch ZXing abgedeckt. Die Idee wird nicht als neu bezeichnet.","standing":"Regal und dgahagan/shelf existieren bereits, der Name ist vergeben, ZXing deckt die Prämisse; die Idee wird nicht als neu bezeichnet.","backlog":"# Backlog\n\n## Epic 1\n\n### Story 1 (mvp)\nAls Nutzer möchte ich Notizen ablegen, damit nichts verloren geht.\n\nAkzeptanzkriterien:\n- Notizen sind auffindbar."}"##;

    fn live_outcome() -> LiveLookOutcome {
        LiveLookOutcome {
            own_repositories: LookPart::Succeeded {
                found: vec!["andre-goldmann/knowledge (private)".to_string()],
                not_found: Vec::new(),
                notes: Vec::new(),
            },
            public_projects: LookPart::Succeeded {
                found: vec![
                    "open-source project 'dgahagan/shelf' — Self-hosted home library catalog".to_string(),
                    "project or product 'Regal' (https://regal.example) — catalogs home libraries".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            },
            taken_names: LookPart::Succeeded {
                found: vec![
                    "GitHub repository 'dgahagan/shelf'".to_string(),
                    "product name 'Shelf' in use (https://shelf.example)".to_string(),
                    "domain 'shelf.com' resolves".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            },
            covered_premises: LookPart::Succeeded {
                found: vec![
                    "premise 'barcode scanning' is provided by 'ZXing' (https://zxing.example)".to_string(),
                ],
                not_found: Vec::new(),
                notes: Vec::new(),
            },
        }
    }

    #[test]
    fn found_public_projects_taken_names_and_covered_premises_reach_the_agent() {
        let root = scratch("live");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE_LIVE);
        let mut look = fresh_look();
        look.outcome = live_outcome();
        let code = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        // A found public project, a taken GitHub repository name, a taken
        // product name, a taken domain, and a covered premise are each part
        // of the evidence the Agent receives.
        let user = &client.user;
        assert!(user.contains("project or product 'Regal' (https://regal.example)"));
        assert!(user.contains("GitHub repository 'dgahagan/shelf'"));
        assert!(user.contains("product name 'Shelf' in use (https://shelf.example)"));
        assert!(user.contains("domain 'shelf.com' resolves"));
        assert!(user.contains("premise 'barcode scanning' is provided by 'ZXing'"));
        // The standing the Agent wrote cites the gathered evidence.
        let memory = memory::load(output).unwrap();
        assert!(memory[0].standing.contains("dgahagan/shelf"));
        assert!(memory[0].standing.contains("ZXing"));
        let dir = artifacts::pair_dir(output, "Shelf");
        assert!(artifacts::description_path(&dir).is_file());
        assert!(artifacts::backlog_path(&dir).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_miss_is_recorded_as_not_found_for_each_kind_of_look() {
        let root = scratch("misses");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Pair Tool", &["a.md", "b.md"])], &[]);
        let mut client = fresh_client(RESPONSE_LIVE);
        let mut look = fresh_look();
        let mut outcome = live_outcome();
        outcome.public_projects = LookPart::Succeeded {
            found: Vec::new(),
            not_found: vec!["public projects: not found".to_string()],
            notes: Vec::new(),
        };
        outcome.taken_names = LookPart::Succeeded {
            found: Vec::new(),
            not_found: vec![
                "GitHub repository name 'Pair Tool': not found".to_string(),
                "product name 'Pair Tool': not found".to_string(),
                "domain 'pair-tool' at any ending probed: not found".to_string(),
            ],
            notes: Vec::new(),
        };
        outcome.covered_premises = LookPart::Succeeded {
            found: Vec::new(),
            not_found: vec!["covered premises: not found".to_string()],
            notes: Vec::new(),
        };
        look.outcome = outcome;
        let code = run(&settings, "grok", "Pair Tool", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        let user = &client.user;
        assert!(user.contains("GitHub repository name 'Pair Tool': not found"));
        assert!(user.contains("product name 'Pair Tool': not found"));
        assert!(user.contains("domain 'pair-tool' at any ending probed: not found"));
        assert!(user.contains("covered premises: not found"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_part_that_did_not_succeed_is_named_and_the_rest_still_counts() {
        let root = scratch("partial");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE_LIVE);
        let mut look = fresh_look();
        let mut outcome = live_outcome();
        outcome.covered_premises =
            LookPart::not_succeeded("the web search exited with code 1");
        look.outcome = outcome;
        let code = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        // The failed part's reason and the succeeded parts' evidence both
        // reach the Agent, which is told to write only from that evidence.
        assert!(client.user.contains("the web search exited with code 1"));
        assert!(client.user.contains("not succeeded"));
        assert!(client.user.contains("project or product 'Regal' (https://regal.example)"));
        let normalized = client
            .system
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(normalized.contains("citing ONLY evidence the payload shows"));
        assert!(normalized.contains("Never call the Idea new"));
        // Both artifacts are still written.
        let dir = artifacts::pair_dir(output, "Shelf");
        assert!(artifacts::description_path(&dir).is_file());
        assert!(artifacts::backlog_path(&dir).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pass_with_no_owner_named_gathers_repositories_for_the_default_owner() {
        let root = scratch("default-owner");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE_OWN);
        let mut look = fresh_look();
        look.outcome.own_repositories = LookPart::Succeeded {
            found: vec![
                "andre-goldmann/knowledge (private)".to_string(),
                "andre-goldmann/medium-md-knowledge-graph-rust (public)".to_string(),
            ],
            not_found: Vec::new(),
            notes: Vec::new(),
        };
        let code = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(look.last_owner.as_deref(), Some(DEFAULT_OWNER));
        // A private repository the credential can see is part of the evidence.
        assert!(client.user.contains("andre-goldmann/knowledge (private)"));
        assert!(client.user.contains("andre-goldmann/medium-md-knowledge-graph-rust (public)"));
        // The standing cites a repository the look gathered.
        let memory = memory::load(output).unwrap();
        assert!(memory[0].standing.contains("Eigenes Repository geprüft"));
        // Both artifacts are still written.
        let dir = artifacts::pair_dir(output, "Shelf");
        assert!(artifacts::description_path(&dir).is_file());
        assert!(artifacts::backlog_path(&dir).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pass_that_names_another_owner_gathers_for_that_owner() {
        let root = scratch("other-owner");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE_OTHER_OWNER);
        let mut look = fresh_look();
        look.outcome.own_repositories = LookPart::Succeeded {
            found: vec!["octocat/hello-world (public)".to_string()],
            not_found: Vec::new(),
            notes: vec!["private own repositories were not checked".to_string()],
        };
        let code = run(&settings, "grok", "Shelf", "octocat", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        assert_eq!(look.last_owner.as_deref(), Some("octocat"));
        assert!(client.user.contains("octocat/hello-world (public)"));
        // The note that private repositories were not checked reaches the Agent.
        assert!(client.user.contains("private own repositories were not checked"));
        let memory = memory::load(output).unwrap();
        assert!(memory[0]
            .standing
            .contains("Private eigene Repositories wurden nicht geprüft"));
        assert!(artifacts::backlog_path(&artifacts::pair_dir(output, "Shelf")).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_part_leaves_the_succeeded_parts_counting_and_both_artifacts_written() {
        let root = scratch("mixed");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(output, &[fixture_idea("Shelf", &["a.md"])], &[]);
        let mut client = fresh_client(RESPONSE_OWN);
        let mut look = fresh_look();
        // The own repositories succeeded; the other parts did not.
        look.outcome.own_repositories = LookPart::Succeeded {
            found: vec!["andre-goldmann/knowledge (private)".to_string()],
            not_found: Vec::new(),
            notes: Vec::new(),
        };
        look.outcome.public_projects = LookPart::not_succeeded("the gh CLI was not found");
        let code = run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        assert_eq!(code, 0);
        // The succeeded part's evidence and the failed part's reason both
        // reach the Agent, which still counts the succeeded part.
        assert!(client.user.contains("andre-goldmann/knowledge (private)"));
        assert!(client.user.contains("the gh CLI was not found"));
        assert!(client.user.contains("not succeeded"));
        // The Agent is told not to add repositories the look did not gather,
        // and to state a note a succeeded part carries.
        let normalized = client
            .system
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(normalized.contains("never add a repository the live look did not gather"));
        assert!(normalized.contains("is stated in the standing"));
        let dir = artifacts::pair_dir(output, "Shelf");
        assert!(artifacts::description_path(&dir).is_file());
        assert!(artifacts::backlog_path(&dir).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_hand_edit_is_trusted_and_a_removed_name_stays_absent_with_its_pair() {
        let root = scratch("hand");
        let settings = settings_for(&root);
        let output = &settings.ideas.output_dir;
        write_report(
            output,
            &[
                fixture_idea("Shelf", &["a.md"]),
                fixture_idea("Pair Tool", &["a.md", "b.md"]),
            ],
            &[],
        );
        let mut client = fresh_client(RESPONSE);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        let mut client = fresh_client(RESPONSE_PAIR_TOOL);
        let mut look = fresh_look();
        run(&settings, "grok", "Pair Tool", "", &mut client, &mut look).unwrap();
        // A hand edit rewords Shelf's standing and removes Pair Tool's name.
        fs::write(
            artifacts::analyzed_path(output),
            "{\"ideas\":[{\"name\":\"Shelf\",\"standing\":\"Hand-edited standing\"}]}",
        )
        .unwrap();
        let mut client = fresh_client(RESPONSE_TWO);
        let mut look = fresh_look();
        run(&settings, "grok", "Shelf", "", &mut client, &mut look).unwrap();
        // The edited standing is what the Agent was shown; the removed name
        // was absent.
        assert!(client.user.contains("Hand-edited standing"));
        assert!(!client.user.contains("Pair Tool"));
        assert!(!client.user.contains("Überschneidung mit Shelf"));
        // The removed Idea's pair remains in place.
        assert!(artifacts::description_path(&artifacts::pair_dir(output, "Pair Tool")).is_file());
        assert!(artifacts::backlog_path(&artifacts::pair_dir(output, "Pair Tool")).is_file());
        let memory = memory::load(output).unwrap();
        assert_eq!(memory.len(), 1);
        assert_eq!(memory[0].name, "Shelf");
        assert_eq!(
            memory[0].standing,
            "Zweite Fassung; die Idee wird weiterhin nicht als neu bezeichnet."
        );
        let _ = fs::remove_dir_all(&root);
    }
}
