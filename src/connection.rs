//! Load a labeled-pair benchmark and the links a stored graph already has.
//!
//! The verifier stays pure. This module is the only place the JSONL benchmark
//! and SQLite meet it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use crate::relationships::{EXPLICIT_LINK, RELATED_TO, SEMANTICALLY_SIMILAR, SHARES_CONCEPT};
use crate::storage::{self, RelationshipRow};
use crate::verifier::{ConnectionValidityInput, LabeledPair, PairRelation, StoredLink};
use crate::vocab::{self, ConceptSpec};

pub fn load_pairs_jsonl(path: &Path) -> Result<Vec<LabeledPair>, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read pairs '{}': {err}", path.display()))?;
    let mut pairs = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row: Value = serde_json::from_str(line).map_err(|err| {
            format!(
                "invalid pairs file '{}': line {}: {err}",
                path.display(),
                line_no + 1
            )
        })?;
        let pair_id = row.get("id").and_then(Value::as_str).unwrap_or("<no id>");
        let label = row.get("label").and_then(Value::as_str).unwrap_or("");
        let relation = PairRelation::parse(label).ok_or_else(|| {
            format!(
                "invalid pairs file '{}': pair {pair_id}: unknown label {label:?}; expected one of [\"strongly_related\", \"partially_related\", \"unrelated\"]",
                path.display()
            )
        })?;
        let source = file_of(&row, "article_a").ok_or_else(|| {
            format!(
                "invalid pairs file '{}': pair {pair_id}: article_a/article_b must carry a 'file' name",
                path.display()
            )
        })?;
        let target = file_of(&row, "article_b").ok_or_else(|| {
            format!(
                "invalid pairs file '{}': pair {pair_id}: article_a/article_b must carry a 'file' name",
                path.display()
            )
        })?;
        let mut quotes = string_list(row.get("evidence_a"));
        quotes.extend(string_list(row.get("evidence_b")));
        pairs.push(LabeledPair {
            source,
            target,
            relation,
            shared_concepts: string_list(row.get("shared_concepts")),
            quotes,
            hard_negative: row
                .get("hard_negative")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    }
    Ok(pairs)
}

fn file_of(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.get("file")?.as_str().map(str::to_string)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn build_connection_input(
    conn: &Connection,
    pairs: Vec<LabeledPair>,
    vocabulary: &[ConceptSpec],
) -> Result<ConnectionValidityInput, String> {
    let articles = storage::list_article_paths(conn)?;
    let path_by_id: BTreeMap<i64, String> = articles
        .iter()
        .map(|article| (article.id, article.path.clone()))
        .collect();
    let mut same_theme_links = Vec::new();
    let mut shared_concept_links = Vec::new();
    let mut similarity_edges = Vec::new();
    let mut explicit_links = Vec::new();
    for row in storage::list_relationships(conn)? {
        let link = stored_link(&row, &path_by_id)?;
        match row.relationship_type.as_str() {
            RELATED_TO => same_theme_links.push(link),
            SHARES_CONCEPT => shared_concept_links.push(link),
            SEMANTICALLY_SIMILAR => similarity_edges.push(link),
            EXPLICIT_LINK => explicit_links.push(link),
            other => {
                return Err(format!(
                    "unknown relationship type {other:?} in article_relationships"
                ));
            }
        }
    }
    Ok(ConnectionValidityInput {
        articles: path_by_id.into_values().collect::<BTreeSet<_>>(),
        alias_table: vocab::build_alias_index(vocabulary),
        pairs,
        same_theme_links,
        shared_concept_links,
        similarity_edges,
        explicit_links,
    })
}

fn stored_link(
    row: &RelationshipRow,
    path_by_id: &BTreeMap<i64, String>,
) -> Result<StoredLink, String> {
    let source = path_by_id.get(&row.source_id).ok_or_else(|| {
        format!(
            "relationship {}->{} ({}) references an article not in 'articles'",
            row.source_id, row.target_id, row.relationship_type
        )
    })?;
    let target = path_by_id.get(&row.target_id).ok_or_else(|| {
        format!(
            "relationship {}->{} ({}) references an article not in 'articles'",
            row.source_id, row.target_id, row.relationship_type
        )
    })?;
    let concepts = row
        .evidence
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some("SHARED_CONCEPT"))
        .filter_map(|item| {
            item.get("concept")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    Ok(StoredLink {
        source: source.clone(),
        target: target.clone(),
        concepts,
        evidence_chunks: Vec::new(),
        score: Some(row.score),
    })
}
