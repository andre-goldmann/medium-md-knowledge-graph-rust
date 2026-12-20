//! Propose product Ideas from the current graph by asking one Agent.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde_json::json;

use crate::dates::{self, Day};
use crate::settings::Settings;
use crate::window;

pub mod artifacts;
mod briefs;
mod client;
mod evidence;
mod filter;
pub mod gate;
mod history;
mod model;
pub mod product_owner;
mod process;
mod prompts;
mod ranking;
mod report;
mod state;

pub use client::{validate_agent, LiveClient, ModelClient};

pub struct IdeasRequest<'a> {
    pub agent: &'a str,
    pub force: bool,
    pub concepts: &'a [String],
    pub after: &'a str,
}

pub fn run_ideas(
    settings: &Settings,
    request: &IdeasRequest,
    client: &mut dyn ModelClient,
) -> Result<u8, String> {
    let output_dir = settings.ideas.output_dir.clone();
    reject_output_dir(
        &output_dir,
        &settings.paths.articles_dir,
        settings.paths.library_home.as_deref(),
    )?;
    let currency = gate::check_graph_currency(settings)?;
    if !currency.current {
        return Err(gate::format_currency_error(&currency));
    }
    let agent = validate_agent(request.agent)?;
    let cutoff = if request.after.trim().is_empty() {
        window::default_after()
    } else {
        window::parse_after_flag(request.after)?
    };
    if currency.articles.is_empty() {
        fs::create_dir_all(&output_dir)
            .map_err(|err| format!("failed to create '{}': {err}", output_dir.display()))?;
        fs::write(
            artifacts::report_path(&output_dir),
            report::render_no_articles_report(client::agent_label(&agent)),
        )
        .map_err(|err| format!("failed to write the Idea report: {err}"))?;
        println!("No Articles were found; no Ideas were proposed and no Agent was asked.");
        return Ok(0);
    }
    run_with_articles(settings, &output_dir, &currency, &agent, request, cutoff, client)
}

fn run_with_articles(
    settings: &Settings,
    output_dir: &Path,
    currency: &gate::GraphCurrency,
    agent: &str,
    request: &IdeasRequest,
    cutoff: Day,
    client: &mut dyn ModelClient,
) -> Result<u8, String> {
    let mut articles = currency.articles.clone();
    articles.sort_by(|left, right| left.path.cmp(&right.path));
    let article_hashes: BTreeMap<String, String> = articles
        .iter()
        .map(|article| (article.path.clone(), article.content_hash.clone()))
        .collect();
    let titles: BTreeMap<String, String> = articles
        .iter()
        .map(|article| (article.path.clone(), article.title.clone()))
        .collect();
    let prior = state::load_run_state(output_dir);
    let staleness = state::evaluate_staleness(
        prior.as_ref(),
        settings,
        &article_hashes,
        request.concepts,
        agent,
        cutoff,
    );
    if !staleness.stale && !request.force {
        println!(
            "No new Ideas were generated: nothing changed since the last idea run (Articles, report language, processing version, Concept filter, cutoff, platform description, Agent). Use --force to ask the Agent anyway."
        );
        return Ok(0);
    }
    if staleness.stale {
        for reason in &staleness.reasons {
            println!("stale: {reason}");
        }
    }
    let window = window::resolve_window(
        &articles
            .iter()
            .map(|article| {
                (
                    article.path.clone(),
                    article.published_at.clone(),
                    article.email_digest_subject.clone(),
                )
            })
            .collect::<Vec<_>>(),
        cutoff,
    );
    let in_window: Vec<_> = articles
        .iter()
        .filter(|article| window.included_paths.contains(&article.path))
        .cloned()
        .collect();
    if in_window.is_empty() {
        fs::create_dir_all(output_dir)
            .map_err(|err| format!("failed to create '{}': {err}", output_dir.display()))?;
        let outside = outside_rows(&window.excluded, &titles);
        fs::write(
            artifacts::report_path(output_dir),
            report::render_empty_window_report(
                client::agent_label(agent),
                &dates::format_flag(cutoff),
                &outside,
            ),
        )
        .map_err(|err| format!("failed to write the Idea report: {err}"))?;
        state::write_run_state(
            output_dir,
            &state::build_run_state(settings, &article_hashes, request.concepts, agent, cutoff),
        )?;
        println!(
            "No Article was published on or after {}: no Ideas were proposed and no Agent was asked.",
            dates::format_flag(cutoff)
        );
        println!("Idea report: {}", artifacts::report_path(output_dir).display());
        return Ok(0);
    }
    let paths_by_id: BTreeMap<i64, String> = in_window
        .iter()
        .map(|article| (article.article_id, article.path.clone()))
        .collect();
    let conn = Connection::open_with_flags(
        &settings.paths.database_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|err| format!("failed to open '{}': {err}", settings.paths.database_path.display()))?;
    let concept_filter = filter::resolve_concept_filter(&conn, request.concepts, &paths_by_id)?;
    if !request.concepts.is_empty() && !concept_filter.selected_any() {
        report_empty_filter(&concept_filter, &articles);
        return Ok(0);
    }
    let omitted = concept_filter.matched_concepts().into_iter().collect();
    let index = evidence::pair_index(
        &conn,
        &in_window
            .iter()
            .map(|article| (article.article_id, article.path.clone()))
            .collect::<Vec<_>>(),
        settings.relationships.minimum_article_similarity,
        settings.relationships.generic_df_ratio,
        &omitted,
    )?;
    drop(conn);
    let eligible = if request.concepts.is_empty() {
        None
    } else {
        Some(concept_filter.eligible_article_paths.clone())
    };
    let history = history::load_history(output_dir);
    let changed_in_window: BTreeSet<String> = staleness
        .changed_articles
        .iter()
        .filter(|path| window.included_paths.contains(*path))
        .cloned()
        .collect();
    let in_window_hashes: BTreeMap<String, String> = in_window
        .iter()
        .map(|article| (article.path.clone(), article.content_hash.clone()))
        .collect();
    let in_window_titles: BTreeMap<String, String> = in_window
        .iter()
        .map(|article| (article.path.clone(), article.title.clone()))
        .collect();
    let payload = briefs::prepare_article_payload(
        output_dir,
        &settings.paths.articles_dir,
        &in_window_hashes,
        &in_window_titles,
        &changed_in_window,
        &settings.ideas.language,
        eligible.as_ref(),
    )?;
    let system = prompts::system_prompt(&settings.ideas.language, &settings.ideas.platform_description);
    let user = prompts::user_payload(
        &payload.entries,
        &history::history_names(&history),
        &settings.ideas.language,
        settings.ideas.max_ideas,
    );
    let response = client.complete(agent, &system, &user)?;
    let parsed = model::parse_model_response(&response)
        .map_err(|err| format!("The ideas model response could not be used: {err}"))?;
    let raw_ideas = parsed
        .get("ideas")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let raw_ideas: Vec<_> = raw_ideas
        .into_iter()
        .filter(|item| item.is_object())
        .collect();
    let available: Vec<(String, String)> = in_window_titles
        .iter()
        .map(|(path, title)| (path.clone(), title.clone()))
        .collect();
    let outcome = model::validate_ideas(&raw_ideas, &available, eligible.as_ref(), &payload.texts);
    let ids_by_path: BTreeMap<String, i64> = in_window
        .iter()
        .map(|article| (article.path.clone(), article.article_id))
        .collect();
    let slim: Vec<crate::combination::Idea> = outcome
        .ideas
        .iter()
        .map(|idea| crate::combination::Idea {
            name: idea.name.clone(),
            articles: idea.articles.clone(),
            pair_evidence: Vec::new(),
        })
        .collect();
    let combination = crate::combination::attach_combination_evidence(&slim, &index, &ids_by_path)?;
    let mut kept = Vec::new();
    for idea in combination.ideas {
        let Some(mut full) = outcome.ideas.iter().find(|item| item.name == idea.name).cloned() else {
            continue;
        };
        full.pair_evidence = idea
            .pair_evidence
            .iter()
            .map(model::PairEvidence::from_combination)
            .collect();
        kept.push(full);
    }
    fs::create_dir_all(output_dir)
        .map_err(|err| format!("failed to create '{}': {err}", output_dir.display()))?;
    briefs::commit_briefs(
        output_dir,
        parsed.get("briefs"),
        &payload.full_text_paths,
        &in_window_hashes,
        &in_window_titles,
        &settings.ideas.language,
        &article_hashes.keys().cloned().collect(),
    )?;
    let published = history::publish(output_dir, &history, &kept, settings.ideas.max_ideas)?;
    let mut dropped = outcome.dropped.clone();
    dropped.extend(combination.dropped);
    dropped.extend(published.dropped);
    artifacts::write_json(
        &artifacts::ideas_path(output_dir),
        &json!({ "ideas": published.published }),
    )?;
    let report_articles: Vec<(String, String)> = in_window_titles
        .iter()
        .map(|(path, title)| (path.clone(), title.clone()))
        .collect();
    let excluded_articles = match &eligible {
        Some(paths) => report_articles
            .iter()
            .filter(|(path, _)| !paths.contains(path))
            .cloned()
            .collect(),
        None => Vec::new(),
    };
    fs::write(
        artifacts::report_path(output_dir),
        report::render_report(&report::ReportData {
            agent: client::agent_label(agent),
            articles: report_articles,
            published: &published.published,
            dropped: &dropped,
            rejected_blocks: &outcome.rejected_blocks,
            removed_articles: &staleness.removed_articles,
            filter_hits: if request.concepts.is_empty() {
                &[]
            } else {
                &concept_filter.hits
            },
            excluded_articles,
            outside_articles: outside_rows(&window.excluded, &titles),
            max_ideas: settings.ideas.max_ideas,
            over_cap: published.over_cap,
        }),
    )
    .map_err(|err| format!("failed to write the Idea report: {err}"))?;
    state::write_run_state(
        output_dir,
        &state::build_run_state(settings, &article_hashes, request.concepts, agent, cutoff),
    )?;
    let full_count = payload.full_text_paths.len();
    let window_note = if window.excluded.is_empty() {
        String::new()
    } else {
        format!("{} outside the window, ", window.excluded.len())
    };
    println!(
        "Proposed {} Idea(s) from {} Article(s) ({}{} dropped, {} rejected building block(s)); {} Article(s) re-read in full, {} sent as briefs.",
        published.published.len(),
        in_window.len(),
        window_note,
        dropped.len(),
        outcome.rejected_blocks.len(),
        full_count,
        in_window.len() - full_count
    );
    println!("Idea report: {}", artifacts::report_path(output_dir).display());
    println!("Ideas: {}", artifacts::ideas_path(output_dir).display());
    println!("Idea history: {}", artifacts::history_path(output_dir).display());
    Ok(0)
}

fn outside_rows(
    excluded: &[(String, String)],
    titles: &BTreeMap<String, String>,
) -> Vec<(String, String, String)> {
    excluded
        .iter()
        .map(|(path, reason)| {
            (
                path.clone(),
                titles.get(path).cloned().unwrap_or_default(),
                reason.clone(),
            )
        })
        .collect()
}

fn reject_output_dir(
    output_dir: &Path,
    articles_dir: &Path,
    library_home: Option<&Path>,
) -> Result<(), String> {
    if let Some(home) = library_home {
        if crate::library_home::is_allowed_generated_location(output_dir, home, articles_dir) {
            return Ok(());
        }
        return Err(format!(
            "The Idea output directory '{}' must be a generated subfolder of the library home '{}', not the Article root.",
            output_dir.display(),
            home.display()
        ));
    }
    let output = crate::library_home::lexical_absolute(output_dir);
    let articles = crate::library_home::lexical_absolute(articles_dir);
    if output == articles
        || articles.components().count() < output.components().count() && output.starts_with(&articles)
    {
        return Err(format!(
            "The Idea output directory '{}' must be outside the articles directory '{}'.",
            output_dir.display(),
            articles_dir.display()
        ));
    }
    Ok(())
}

fn report_empty_filter(filter_result: &filter::ConceptFilterResult, articles: &[gate::GraphArticle]) {
    let unmatched = filter_result.unmatched_words();
    if !unmatched.is_empty() {
        let words = unmatched
            .iter()
            .map(|word| format!("'{word}'"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "The Concept filter word(s) {words} matched no concept name or alias: no Articles were selected."
        );
    } else {
        println!(
            "The Concept filter matched concept(s) {} that no Article mentions: no Articles were selected.",
            filter_result.matched_concepts().join(", ")
        );
    }
    println!("Articles in the graph:");
    for article in articles {
        let title = if article.title.is_empty() {
            article.path.as_str()
        } else {
            article.title.as_str()
        };
        println!("- {title} (`{}`)", article.path);
    }
    println!("The Agent was skipped and nothing was written.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::sha256_file;
    use rusqlite::params;
    use std::path::PathBuf;

    struct FakeClient {
        calls: usize,
        body: String,
    }

    impl ModelClient for FakeClient {
        fn complete(&mut self, _agent: &str, _system: &str, _user: &str) -> Result<String, String> {
            self.calls += 1;
            Ok(self.body.clone())
        }
    }

    #[test]
    fn a_current_article_is_proposed_once_and_the_repeat_skips_the_agent() {
        let root = scratch("once");
        let articles = root.join("articles");
        let output = root.join("out");
        fs::create_dir_all(&articles).unwrap();
        let body = "# Notes\n\nSee https://github.com/acme/real for the tool.\n";
        fs::write(articles.join("notes.md"), body).unwrap();
        let hash = sha256_file(&articles.join("notes.md")).unwrap();
        let mut settings = Settings::default();
        settings.paths.articles_dir = articles;
        settings.paths.database_path = root.join("knowledge.db");
        settings.ideas.output_dir = output.clone();
        let conn = crate::graph_store::connect(&settings.paths.database_path).unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, published_at, created_at, updated_at)
             VALUES ('notes.md', 'Notes', ?1, '2026-02-02', 't', 't')",
            params![hash],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO processing_state
             (path, content_hash, stages_completed, schema_version, model_version, processing_version, updated_at)
             VALUES ('notes.md', ?1, '[\"1\",\"2\",\"3\",\"4\",\"5\",\"6\",\"7\"]', '2', 'model', 'v4', 't')",
            params![hash],
        )
        .unwrap();
        drop(conn);
        let response = r#"{"ideas":[{"name":"Shelf","pitch":"A shelf","problem":"Lost notes","solution":"Keep them","building_blocks":[{"name":"Real","url":"https://github.com/acme/real"}],"target_group":"Operators","monetization":"None","mvp_scope":"One page","effort":"Small","rating":4,"rating_rationale":"Direct","articles":["notes.md"],"platform_fit":"helps the catalog"}],"briefs":[{"path":"notes.md","paraphrase":"A note about a tool.","problem":"Lost","approach":"Link","mentioned_projects":[]}]}"#;
        let mut client = FakeClient { calls: 0, body: response.into() };
        let code = run_ideas(
            &settings,
            &IdeasRequest { agent: "grok", force: false, concepts: &[], after: "" },
            &mut client,
        )
        .unwrap();
        assert_eq!(code, 0);
        assert_eq!(client.calls, 1);
        let report = fs::read_to_string(output.join("idea-report.md")).unwrap();
        assert!(report.contains("Agent: Grok"));
        assert!(report.contains("### 1. Shelf (Single-article Idea)"));
        assert!(output.join("ideas.json").is_file());
        assert!(output.join("idea-history.json").is_file());
        let again = run_ideas(
            &settings,
            &IdeasRequest { agent: "grok", force: false, concepts: &[], after: "" },
            &mut client,
        )
        .unwrap();
        assert_eq!(again, 0);
        assert_eq!(client.calls, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unknown_agent_and_an_empty_window_write_nothing_or_only_the_report() {
        let root = scratch("gate");
        fs::create_dir_all(root.join("articles")).unwrap();
        let mut settings = Settings::default();
        settings.paths.articles_dir = root.join("articles");
        settings.paths.database_path = root.join("knowledge.db");
        settings.ideas.output_dir = root.join("out");
        let _conn = crate::graph_store::connect(&settings.paths.database_path).unwrap();
        let mut client = FakeClient { calls: 0, body: String::new() };
        let error = run_ideas(
            &settings,
            &IdeasRequest { agent: "", force: false, concepts: &[], after: "" },
            &mut client,
        )
        .unwrap_err();
        assert!(error.contains("needs an Agent"));
        assert!(!settings.ideas.output_dir.join("idea-report.md").exists());
        let conn = crate::graph_store::connect(&settings.paths.database_path).unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, published_at, created_at, updated_at)
             VALUES ('old.md', 'Old', 'h', '2020-01-01', 't', 't')",
            [],
        )
        .unwrap();
        fs::write(settings.paths.articles_dir.join("old.md"), "old\n").unwrap();
        let hash = sha256_file(&settings.paths.articles_dir.join("old.md")).unwrap();
        conn.execute("UPDATE articles SET content_hash = ?1 WHERE path = 'old.md'", params![hash]).unwrap();
        conn.execute(
            "INSERT INTO processing_state
             (path, content_hash, stages_completed, schema_version, model_version, processing_version, updated_at)
             VALUES ('old.md', ?1, '[\"1\",\"2\",\"3\",\"4\",\"5\",\"6\",\"7\"]', '2', 'model', 'v4', 't')",
            params![hash],
        )
        .unwrap();
        drop(conn);
        let code = run_ideas(
            &settings,
            &IdeasRequest { agent: "zai", force: false, concepts: &[], after: "" },
            &mut client,
        )
        .unwrap();
        assert_eq!(code, 0);
        assert_eq!(client.calls, 0);
        let report = fs::read_to_string(settings.ideas.output_dir.join("idea-report.md")).unwrap();
        assert!(report.contains("Agent: z.ai"));
        assert!(report.contains("No Article was published on or after 01.01.2026"));
        let _ = fs::remove_dir_all(&root);
    }

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("kg-ideas-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }
}
