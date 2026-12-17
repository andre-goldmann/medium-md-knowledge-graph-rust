//! What the last successful idea run remembers, and whether this run must ask again.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};

use crate::dates::{self, Day};
use crate::settings::Settings;

use super::artifacts;

#[derive(Clone, Debug)]
pub struct IdeaRunState {
    pub language: String,
    pub processing_version: String,
    pub platform_description: String,
    pub concept_filter: Vec<String>,
    pub after: String,
    pub article_hashes: BTreeMap<String, String>,
    pub agent: String,
    pub completed_at: String,
}

#[derive(Clone, Debug)]
pub struct Staleness {
    pub stale: bool,
    pub reasons: Vec<String>,
    pub changed_articles: Vec<String>,
    pub removed_articles: Vec<String>,
}

pub fn normalize_filter(words: &[String]) -> Vec<String> {
    words
        .iter()
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

pub fn load_run_state(output_dir: &Path) -> Option<IdeaRunState> {
    let payload = artifacts::read_json(&artifacts::run_state_path(output_dir))?;
    let Value::Object(map) = payload else {
        return None;
    };
    let hashes = map
        .get("article_hashes")
        .and_then(Value::as_object)
        .map(|hashes| {
            hashes
                .iter()
                .filter_map(|(path, hash)| hash.as_str().map(|hash| (path.clone(), hash.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let concept_filter = map
        .get("concept_filter")
        .and_then(Value::as_array)
        .map(|words| {
            normalize_filter(
                &words
                    .iter()
                    .filter_map(|word| word.as_str().map(str::to_string))
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap_or_default();
    Some(IdeaRunState {
        language: map
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("en")
            .to_string(),
        processing_version: map
            .get("processing_version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        platform_description: map
            .get("platform_description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        concept_filter,
        after: map.get("after").and_then(Value::as_str).unwrap_or("").to_string(),
        article_hashes: hashes,
        agent: map.get("agent").and_then(Value::as_str).unwrap_or("").to_string(),
        completed_at: map
            .get("completed_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

pub fn write_run_state(output_dir: &Path, state: &IdeaRunState) -> Result<(), String> {
    artifacts::write_json(
        &artifacts::run_state_path(output_dir),
        &json!({
            "language": state.language,
            "processing_version": state.processing_version,
            "platform_description": state.platform_description,
            "concept_filter": state.concept_filter,
            "after": state.after,
            "article_hashes": state.article_hashes,
            "agent": state.agent,
            "completed_at": state.completed_at,
        }),
    )
}

pub fn build_run_state(
    settings: &Settings,
    article_hashes: &BTreeMap<String, String>,
    concept_filter: &[String],
    agent: &str,
    after: Day,
) -> IdeaRunState {
    IdeaRunState {
        language: settings.ideas.language.clone(),
        processing_version: settings.pipeline.processing_version.clone(),
        platform_description: settings.ideas.platform_description.clone(),
        concept_filter: normalize_filter(concept_filter),
        after: dates::format_flag(after),
        article_hashes: article_hashes.clone(),
        agent: agent.to_string(),
        completed_at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string(),
    }
}

pub fn evaluate_staleness(
    state: Option<&IdeaRunState>,
    settings: &Settings,
    article_hashes: &BTreeMap<String, String>,
    concept_filter: &[String],
    agent: &str,
    after: Day,
) -> Staleness {
    let Some(state) = state else {
        return Staleness {
            stale: true,
            reasons: vec!["no previous idea run".into()],
            changed_articles: article_hashes.keys().cloned().collect(),
            removed_articles: Vec::new(),
        };
    };
    let mut reasons = Vec::new();
    if state.language != settings.ideas.language {
        reasons.push(format!("report language changed from '{}'", state.language));
    }
    if state.processing_version != settings.pipeline.processing_version {
        reasons.push(format!(
            "processing version changed from '{}' to '{}'",
            state.processing_version, settings.pipeline.processing_version
        ));
    }
    if state.platform_description != settings.ideas.platform_description {
        reasons.push("platform description changed".into());
    }
    if state.agent != agent {
        reasons.push("Agent changed".into());
    }
    let current_filter = normalize_filter(concept_filter);
    if state.concept_filter != current_filter {
        reasons.push(format!(
            "Concept filter changed from [{}] to [{}]",
            display_filter(&state.concept_filter),
            display_filter(&current_filter)
        ));
    }
    let current_after = dates::format_flag(after);
    if state.after != current_after {
        let previous = if state.after.is_empty() { "none" } else { state.after.as_str() };
        reasons.push(format!("cutoff changed from {previous} to {current_after}"));
    }
    let mut added: Vec<String> = article_hashes
        .keys()
        .filter(|path| !state.article_hashes.contains_key(*path))
        .cloned()
        .collect();
    added.sort();
    let mut removed: Vec<String> = state
        .article_hashes
        .keys()
        .filter(|path| !article_hashes.contains_key(*path))
        .cloned()
        .collect();
    removed.sort();
    let mut changed: Vec<String> = article_hashes
        .keys()
        .filter(|path| {
            state
                .article_hashes
                .get(*path)
                .is_some_and(|hash| hash != &article_hashes[*path])
        })
        .cloned()
        .collect();
    changed.sort();
    for path in &added {
        reasons.push(format!("article added: {path}"));
    }
    for path in &removed {
        reasons.push(format!("article removed: {path}"));
    }
    for path in &changed {
        reasons.push(format!("article changed: {path}"));
    }
    let mut changed_articles = added;
    changed_articles.extend(changed);
    changed_articles.sort();
    Staleness {
        stale: !reasons.is_empty(),
        reasons,
        changed_articles,
        removed_articles: removed,
    }
}

fn display_filter(words: &[String]) -> String {
    if words.is_empty() {
        "none".into()
    } else {
        words.join(", ")
    }
}
