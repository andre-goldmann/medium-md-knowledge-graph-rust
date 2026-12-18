//! Refuse an ideas run unless the graph matches the Articles on disk and every stage finished.

use std::collections::BTreeSet;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::pipeline::{rel_path, scan_articles, sha256_file, ARTICLE_STAGES, GRAPH_STAGES};
use crate::settings::Settings;

const RUN_PIPELINE_HINT: &str = "Run the graph pipeline ('knowledge run') first.";

#[derive(Clone, Debug)]
pub struct GraphArticle {
    pub article_id: i64,
    pub path: String,
    pub title: String,
    pub content_hash: String,
    pub published_at: String,
    pub email_digest_subject: String,
}

#[derive(Clone, Debug)]
pub struct GraphCurrency {
    pub current: bool,
    pub reasons: Vec<String>,
    pub articles: Vec<GraphArticle>,
    #[allow(dead_code)]
    pub stored_processing_version: String,
}

pub fn check_graph_currency(settings: &Settings) -> Result<GraphCurrency, String> {
    let db_path = &settings.paths.database_path;
    if !db_path.exists() || !schema_present(db_path)? {
        return Ok(GraphCurrency {
            current: false,
            reasons: vec![format!("no knowledge database found at '{}'", db_path.display())],
            articles: Vec::new(),
            stored_processing_version: String::new(),
        });
    }
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| format!("failed to open '{}': {err}", db_path.display()))?;
    let articles = list_articles(&conn)?;
    let state = load_state(&conn)?;
    let mut reasons = Vec::new();
    let mut disk_hashes = std::collections::BTreeMap::new();
    let scanned = scan_articles(&settings.paths.articles_dir, &settings.paths.exclude_dirs)?;
    for path in scanned {
        disk_hashes.insert(rel_path(&settings.paths.articles_dir, &path), sha256_file(&path)?);
    }
    let graph_hashes: std::collections::BTreeMap<_, _> = articles
        .iter()
        .map(|article| (article.path.clone(), article.content_hash.clone()))
        .collect();
    for path in difference(&disk_hashes, &graph_hashes) {
        reasons.push(format!("article on disk is not in the graph: {path}"));
    }
    for path in difference(&graph_hashes, &disk_hashes) {
        reasons.push(format!("article in the graph is missing from disk: {path}"));
    }
    let mut changed: Vec<String> = disk_hashes
        .keys()
        .filter(|path| graph_hashes.get(*path).is_some_and(|hash| hash != &disk_hashes[*path]))
        .cloned()
        .collect();
    changed.sort();
    for path in changed {
        reasons.push(format!("article changed since the last graph run: {path}"));
    }
    let stored_versions: BTreeSet<&str> = state
        .iter()
        .map(|(_, row)| row.processing_version.as_str())
        .collect();
    let mut stored_processing_version = if stored_versions.len() == 1 {
        stored_versions.iter().next().copied().unwrap_or("").to_string()
    } else {
        String::new()
    };
    let configured = &settings.pipeline.processing_version;
    if !articles.is_empty() && state.is_empty() {
        reasons.push("graph articles carry no processing state".into());
        stored_processing_version.clear();
    } else if stored_processing_version != *configured && !articles.is_empty() {
        reasons.push(format!(
            "graph processing version '{stored_processing_version}' does not match the configured '{configured}'"
        ));
    }
    for path in difference(&graph_hashes, &state_hashes(&state)) {
        reasons.push(format!("article in the graph has no processing state: {path}"));
    }
    let mut hash_mismatch: Vec<String> = graph_hashes
        .keys()
        .filter(|path| {
            state
                .iter()
                .find(|(stored, _)| stored == *path)
                .is_some_and(|(_, row)| row.content_hash != graph_hashes[*path])
        })
        .cloned()
        .collect();
    hash_mismatch.sort();
    for path in hash_mismatch {
        reasons.push(format!(
            "article processing state does not match the stored article: {path}"
        ));
    }
    let mut incomplete: Vec<String> = graph_hashes
        .keys()
        .filter(|path| {
            state.iter().find(|(stored, _)| stored == *path).is_some_and(|(_, row)| {
                !ARTICLE_STAGES.iter().chain(GRAPH_STAGES.iter()).all(|stage| row.stages.iter().any(|stored| stored == *stage))
            })
        })
        .cloned()
        .collect();
    incomplete.sort();
    for path in incomplete {
        reasons.push(format!(
            "graph build for '{path}' did not complete every pipeline stage"
        ));
    }
    Ok(GraphCurrency {
        current: reasons.is_empty(),
        reasons,
        articles,
        stored_processing_version,
    })
}

pub fn format_currency_error(currency: &GraphCurrency) -> String {
    let mut lines = vec!["The knowledge graph is not current; no Ideas were proposed.".to_string()];
    lines.extend(currency.reasons.iter().map(|reason| format!("- {reason}")));
    lines.push(RUN_PIPELINE_HINT.to_string());
    lines.join("\n")
}

fn schema_present(db_path: &Path) -> Result<bool, String> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| format!("failed to open '{}': {err}", db_path.display()))?;
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .map_err(|err| err.to_string())?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    let mut tables = BTreeSet::new();
    for name in names {
        tables.insert(name.map_err(|err| err.to_string())?);
    }
    Ok(tables.contains("articles") && tables.contains("processing_state"))
}

fn list_articles(conn: &Connection) -> Result<Vec<GraphArticle>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, path, title, content_hash, published_at, email_digest_subject
             FROM articles ORDER BY path",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(GraphArticle {
                article_id: row.get(0)?,
                path: row.get(1)?,
                title: row.get(2)?,
                content_hash: row.get(3)?,
                published_at: row.get(4)?,
                email_digest_subject: row.get(5)?,
            })
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())
}

struct StateRow {
    content_hash: String,
    stages: Vec<String>,
    processing_version: String,
}

fn load_state(conn: &Connection) -> Result<Vec<(String, StateRow)>, String> {
    let mut stmt = conn
        .prepare("SELECT path, content_hash, stages_completed, processing_version FROM processing_state")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (path, content_hash, stages, processing_version) = row.map_err(|err| err.to_string())?;
        let stages = serde_json::from_str(&stages).unwrap_or_default();
        out.push((
            path,
            StateRow {
                content_hash,
                stages,
                processing_version,
            },
        ));
    }
    Ok(out)
}

fn state_hashes(state: &[(String, StateRow)]) -> std::collections::BTreeMap<String, String> {
    state
        .iter()
        .map(|(path, row)| (path.clone(), row.content_hash.clone()))
        .collect()
}

fn difference(
    left: &std::collections::BTreeMap<String, String>,
    right: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let mut paths: Vec<String> = left
        .keys()
        .filter(|path| !right.contains_key(*path))
        .cloned()
        .collect();
    paths.sort();
    paths
}
