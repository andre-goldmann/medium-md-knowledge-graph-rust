//! Idea history: names already proposed, which the developer can edit by hand.

use std::path::Path;

use serde_json::{json, Value};

use super::artifacts;
use super::model::{BuildingBlock, Idea};
use super::ranking;

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub name: String,
    pub pitch: String,
    pub articles: Vec<String>,
    pub building_blocks: Vec<BuildingBlock>,
}

impl HistoryEntry {
    fn from_idea(idea: &Idea) -> Self {
        Self {
            name: idea.name.clone(),
            pitch: idea.pitch.clone(),
            articles: idea.articles.clone(),
            building_blocks: idea.building_blocks.clone(),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "pitch": self.pitch,
            "articles": self.articles,
            "building_blocks": self.building_blocks,
        })
    }
}

pub struct PublishOutcome {
    pub published: Vec<Idea>,
    pub dropped: Vec<(String, String)>,
    pub over_cap: usize,
}

pub fn load_history(output_dir: &Path) -> Vec<HistoryEntry> {
    let Some(payload) = artifacts::read_json(&artifacts::history_path(output_dir)) else {
        return Vec::new();
    };
    let Some(items) = payload.get("ideas").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for raw in items {
        let Some(map) = raw.as_object() else {
            continue;
        };
        let Some(name) = map.get("name").and_then(Value::as_str) else {
            continue;
        };
        let articles = map
            .get("articles")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let building_blocks = map
            .get("building_blocks")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(BuildingBlock::from_value).collect())
            .unwrap_or_default();
        entries.push(HistoryEntry {
            name: name.to_string(),
            pitch: map
                .get("pitch")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            articles,
            building_blocks,
        });
    }
    entries
}

pub fn history_names(history: &[HistoryEntry]) -> Vec<String> {
    history.iter().map(|entry| entry.name.clone()).collect()
}

pub fn publish(
    output_dir: &Path,
    history: &[HistoryEntry],
    ideas: &[Idea],
    max_ideas: i64,
) -> Result<PublishOutcome, String> {
    let (after_history, history_dropped) = apply_omit_and_rename(ideas, history);
    let (published, skipped, over_cap) = ranking::select_published(&after_history, max_ideas);
    write_history(output_dir, &append_published(history, &published))?;
    let mut dropped = history_dropped;
    dropped.extend(skipped);
    Ok(PublishOutcome {
        published,
        dropped,
        over_cap,
    })
}

fn write_history(output_dir: &Path, history: &[HistoryEntry]) -> Result<(), String> {
    artifacts::write_json(
        &artifacts::history_path(output_dir),
        &json!({ "ideas": history.iter().map(HistoryEntry::to_json).collect::<Vec<_>>() }),
    )
}

fn append_published(history: &[HistoryEntry], ideas: &[Idea]) -> Vec<HistoryEntry> {
    let mut entries = history.to_vec();
    let mut known: Vec<String> = entries.iter().map(|entry| entry.name.to_lowercase()).collect();
    for idea in ideas {
        if known.iter().any(|name| name == &idea.name.to_lowercase()) {
            continue;
        }
        known.push(idea.name.to_lowercase());
        entries.push(HistoryEntry::from_idea(idea));
    }
    entries
}

fn apply_omit_and_rename(
    ideas: &[Idea],
    prior_history: &[HistoryEntry],
) -> (Vec<Idea>, Vec<(String, String)>) {
    let mut published = Vec::new();
    let mut dropped = Vec::new();
    let mut taken: Vec<String> = prior_history
        .iter()
        .map(|entry| entry.name.to_lowercase())
        .collect();
    for idea in ideas {
        let entry = prior_history
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(&idea.name));
        let Some(entry) = entry else {
            taken.push(idea.name.to_lowercase());
            published.push(idea.clone());
            continue;
        };
        if extends(entry, idea) {
            let new_name = fresh_name(&idea.name, &taken);
            taken.push(new_name.to_lowercase());
            let mut renamed = idea.clone();
            renamed.name = new_name;
            renamed.builds_on = entry.name.clone();
            published.push(renamed);
            continue;
        }
        dropped.push((
            idea.name.clone(),
            "name already in the Idea history (proposed on an earlier run)".into(),
        ));
    }
    (published, dropped)
}

fn extends(entry: &HistoryEntry, idea: &Idea) -> bool {
    if idea.articles.iter().any(|path| !entry.articles.contains(path)) {
        return true;
    }
    let entry_urls: Vec<&str> = entry
        .building_blocks
        .iter()
        .filter(|block| !block.url.is_empty())
        .map(|block| block.url.as_str())
        .collect();
    let entry_names: Vec<&str> = entry
        .building_blocks
        .iter()
        .map(|block| block.name.as_str())
        .collect();
    for block in &idea.building_blocks {
        if !block.url.is_empty() && !entry_urls.contains(&block.url.as_str()) {
            return true;
        }
        if block.url.is_empty() && !entry_names.contains(&block.name.as_str()) {
            return true;
        }
    }
    false
}

fn fresh_name(name: &str, taken: &[String]) -> String {
    let mut candidate = name.to_string();
    let mut counter = 2;
    while taken.iter().any(|stored| stored == &candidate.to_lowercase()) {
        candidate = format!("{name} ({counter})");
        counter += 1;
    }
    candidate
}
