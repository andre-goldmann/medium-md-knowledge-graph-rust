//! SQLite schema shared with the Python graph, plus the reads `verify` needs.
//!
//! Opening an existing database for verification is read-only, so a check
//! against a graph that already exists does not write a journal beside it.

use rusqlite::{Connection, OpenFlags};

pub const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS articles (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    author TEXT NOT NULL DEFAULT '',
    source_url TEXT NOT NULL DEFAULT '',
    published_at TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]',
    content_hash TEXT NOT NULL,
    reading_time TEXT NOT NULL DEFAULT '',
    post_id TEXT NOT NULL DEFAULT '',
    email_digest_subject TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chunks (
    id INTEGER PRIMARY KEY,
    article_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    heading_path TEXT NOT NULL DEFAULT '',
    text TEXT NOT NULL,
    token_count INTEGER NOT NULL,
    embedding_index INTEGER,
    UNIQUE (article_id, position)
);

CREATE TABLE IF NOT EXISTS concepts (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    category TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS concept_aliases (
    id INTEGER PRIMARY KEY,
    concept_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
    alias TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS chunk_concepts (
    id INTEGER PRIMARY KEY,
    chunk_id INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
    concept_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
    frequency INTEGER NOT NULL DEFAULT 1,
    method TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    UNIQUE (chunk_id, concept_id, method)
);

CREATE TABLE IF NOT EXISTS article_concepts (
    id INTEGER PRIMARY KEY,
    article_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    concept_id INTEGER NOT NULL REFERENCES concepts(id) ON DELETE CASCADE,
    method TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    frequency INTEGER NOT NULL DEFAULT 1,
    in_heading INTEGER NOT NULL DEFAULT 0,
    salient INTEGER NOT NULL DEFAULT 0,
    quotes TEXT NOT NULL DEFAULT '[]',
    UNIQUE (article_id, concept_id, method)
);

CREATE TABLE IF NOT EXISTS article_links (
    id INTEGER PRIMARY KEY,
    article_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    link_type TEXT NOT NULL,
    target TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    source_heading_path TEXT NOT NULL DEFAULT '',
    resolved INTEGER NOT NULL DEFAULT 0,
    target_article_id INTEGER REFERENCES articles(id) ON DELETE SET NULL,
    target_article_path TEXT,
    extraction_method TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    UNIQUE (article_id, link_type, target, label)
);

CREATE TABLE IF NOT EXISTS chunk_similarities (
    id INTEGER PRIMARY KEY,
    source_chunk_id INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
    target_chunk_id INTEGER NOT NULL REFERENCES chunks(id) ON DELETE CASCADE,
    similarity REAL NOT NULL,
    model_version TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    UNIQUE (source_chunk_id, target_chunk_id, model_version)
);

CREATE TABLE IF NOT EXISTS article_relationships (
    id INTEGER PRIMARY KEY,
    source_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    target_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    relationship_type TEXT NOT NULL,
    score REAL NOT NULL,
    evidence TEXT NOT NULL DEFAULT '[]',
    extraction_method TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    UNIQUE (source_id, target_id, relationship_type)
);

CREATE TABLE IF NOT EXISTS pair_diagnostics (
    source_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    target_id INTEGER NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
    semantic_score REAL NOT NULL,
    idf_weighted_jaccard REAL NOT NULL,
    specific_shared TEXT NOT NULL DEFAULT '[]',
    generic_shared TEXT NOT NULL DEFAULT '[]',
    specific_idf_sum REAL NOT NULL,
    fired_rules TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (source_id, target_id)
);

CREATE TABLE IF NOT EXISTS processing_state (
    path TEXT PRIMARY KEY,
    content_hash TEXT NOT NULL,
    stages_completed TEXT NOT NULL DEFAULT '[]',
    schema_version TEXT NOT NULL,
    model_version TEXT NOT NULL,
    processing_version TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS embedding_cache (
    input_hash TEXT NOT NULL,
    model_version TEXT NOT NULL,
    dim INTEGER NOT NULL,
    vector BLOB NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (input_hash, model_version)
);

CREATE VIRTUAL TABLE IF NOT EXISTS articles_fts USING fts5(title, path);
CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(heading_path, text);
CREATE VIRTUAL TABLE IF NOT EXISTS concepts_fts USING fts5(name, aliases);
"#;

pub fn initialize_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(SCHEMA_SQL)
        .map_err(|err| format!("failed to initialize schema: {err}"))?;
    Ok(())
}

pub fn connect_readonly(path: &std::path::Path) -> Result<Connection, String> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|err| format!("failed to open '{}': {err}", path.display()))
}

pub fn connect_memory() -> Result<Connection, String> {
    let conn = Connection::open_in_memory()
        .map_err(|err| format!("failed to open memory database: {err}"))?;
    conn.execute_batch("PRAGMA foreign_keys = ON")
        .map_err(|err| format!("failed to enable foreign keys: {err}"))?;
    initialize_schema(&conn)?;
    Ok(conn)
}

#[derive(Clone, Debug)]
pub struct ArticlePath {
    pub id: i64,
    pub path: String,
}

#[derive(Clone, Debug)]
pub struct RelationshipRow {
    pub source_id: i64,
    pub target_id: i64,
    pub relationship_type: String,
    pub score: f64,
    pub evidence: Vec<serde_json::Value>,
}

pub fn list_article_paths(conn: &Connection) -> Result<Vec<ArticlePath>, String> {
    let mut statement = conn
        .prepare("SELECT id, path FROM articles ORDER BY path")
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok(ArticlePath {
                id: row.get(0)?,
                path: row.get(1)?,
            })
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())
}

pub fn list_relationships(conn: &Connection) -> Result<Vec<RelationshipRow>, String> {
    let mut statement = conn
        .prepare(
            "SELECT source_id, target_id, relationship_type, score, evidence
             FROM article_relationships
             ORDER BY score DESC, source_id, target_id",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            let evidence: String = row.get(4)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                evidence,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (source_id, target_id, relationship_type, score, evidence) =
            row.map_err(|err| err.to_string())?;
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&evidence).map_err(|err| {
            format!("relationship {source_id}->{target_id} evidence is not a JSON list: {err}")
        })?;
        out.push(RelationshipRow {
            source_id,
            target_id,
            relationship_type,
            score,
            evidence: parsed,
        });
    }
    Ok(out)
}
