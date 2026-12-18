//! Writes for a pipeline run. Reads used by `verify` stay in `storage`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::relationships::RelationshipRecord;
use crate::storage::{self, SCHEMA_SQL};

pub const SCHEMA_VERSION: &str = "2";
pub const VOCAB_MATCH: &str = "vocabulary_match_longest_first";
pub const FRONTMATTER_TAG: &str = "frontmatter_tag";
pub const MARKDOWN_AST: &str = "markdown_ast";
pub const NOUN_PHRASE: &str = "noun_phrase_tfidf";
pub const ENTITY_RULER: &str = "spacy_entity_ruler";
pub const SPACY_NER: &str = "spacy_ner";

pub fn connect(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create '{}': {err}", parent.display()))?;
        }
    }
    let conn = Connection::open(path)
        .map_err(|err| format!("failed to open '{}': {err}", path.display()))?;
    conn.execute_batch("PRAGMA foreign_keys = ON")
        .map_err(|err| format!("failed to enable foreign keys: {err}"))?;
    conn.execute_batch(SCHEMA_SQL)
        .map_err(|err| format!("failed to initialize schema: {err}"))?;
    let _ = storage::initialize_schema;
    Ok(conn)
}

pub fn utc_now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn upsert_article(
    conn: &Connection,
    path: &str,
    content_hash: &str,
    title: &str,
    author: &str,
    source_url: &str,
    published_at: &str,
    tags: &[String],
    reading_time: &str,
    post_id: &str,
    email_digest_subject: &str,
) -> Result<i64, String> {
    let now = utc_now();
    let tags_json = serde_json::to_string(tags).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO articles (path, title, author, source_url, published_at, tags,
            content_hash, reading_time, post_id, email_digest_subject, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title, author = excluded.author, source_url = excluded.source_url,
            published_at = excluded.published_at, tags = excluded.tags,
            content_hash = excluded.content_hash, reading_time = excluded.reading_time,
            post_id = excluded.post_id, email_digest_subject = excluded.email_digest_subject,
            updated_at = excluded.updated_at",
        params![
            path, title, author, source_url, published_at, tags_json, content_hash, reading_time,
            post_id, email_digest_subject, now
        ],
    )
    .map_err(|err| err.to_string())?;
    conn.query_row("SELECT id FROM articles WHERE path = ?1", [path], |row| row.get(0))
        .map_err(|err| err.to_string())
}

pub fn upsert_concept(
    conn: &Connection,
    name: &str,
    category: &str,
    status: &str,
    aliases: &[String],
) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO concepts (name, category, status, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(name) DO UPDATE SET category = excluded.category, status = excluded.status
         WHERE concepts.status != 'approved'",
        params![name, category, status, utc_now()],
    )
    .map_err(|err| err.to_string())?;
    let id = conn
        .query_row("SELECT id FROM concepts WHERE name = ?1", [name], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    replace_concept_aliases(conn, id, aliases)?;
    Ok(id)
}

/// The alias list for one Concept matches the merged vocabulary exactly.
pub fn replace_concept_aliases(
    conn: &Connection,
    concept_id: i64,
    aliases: &[String],
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM concept_aliases WHERE concept_id = ?1",
        [concept_id],
    )
    .map_err(|err| err.to_string())?;
    for alias in aliases {
        conn.execute(
            "INSERT INTO concept_aliases (concept_id, alias) VALUES (?1, ?2)
             ON CONFLICT(alias) DO UPDATE SET concept_id = excluded.concept_id",
            params![concept_id, alias],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn with_savepoint(
    conn: &Connection,
    name: &str,
    work: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    conn.execute_batch(&format!("SAVEPOINT {name}"))
        .map_err(|err| err.to_string())?;
    match work(conn) {
        Ok(()) => conn
            .execute_batch(&format!("RELEASE {name}"))
            .map_err(|err| err.to_string()),
        Err(err) => {
            let _ = conn.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"));
            Err(err)
        }
    }
}

pub fn with_transaction(
    conn: &Connection,
    work: impl FnOnce(&Connection) -> Result<(), String>,
) -> Result<(), String> {
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|err| err.to_string())?;
    match work(conn) {
        Ok(()) => conn
            .execute_batch("COMMIT")
            .map_err(|err| err.to_string()),
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err)
        }
    }
}

pub fn remove_stages(conn: &Connection, path: &str, drop: &[&str]) -> Result<(), String> {
    let row: Option<(String, String, String, String)> = conn
        .query_row(
            "SELECT content_hash, model_version, processing_version, stages_completed
             FROM processing_state WHERE path = ?1",
            [path],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .ok();
    let Some((hash, model, version, prior)) = row else {
        return Ok(());
    };
    let mut completed: Vec<String> = serde_json::from_str(&prior).unwrap_or_default();
    completed.retain(|stage| !drop.iter().any(|remove| *remove == stage));
    let refs: Vec<&str> = completed.iter().map(String::as_str).collect();
    record_state(conn, path, &hash, &refs, &model, &version)
}

pub fn replace_chunks(
    conn: &Connection,
    article_id: i64,
    chunks: &[(usize, String, String, usize)],
) -> Result<Vec<(i64, usize, String, String)>, String> {
    conn.execute("DELETE FROM chunks WHERE article_id = ?1", [article_id])
        .map_err(|err| err.to_string())?;
    let mut stored = Vec::new();
    for (position, heading, text, tokens) in chunks {
        conn.execute(
            "INSERT INTO chunks (article_id, position, heading_path, text, token_count) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![article_id, *position as i64, heading, text, *tokens as i64],
        )
        .map_err(|err| err.to_string())?;
        let id = conn.last_insert_rowid();
        stored.push((id, *position, heading.clone(), text.clone()));
    }
    Ok(stored)
}

pub fn replace_article_mentions(
    conn: &Connection,
    article_id: i64,
    mentions: &[(i64, i64, bool, bool, Vec<String>)],
    tag_ids: &[i64],
    processing_version: &str,
) -> Result<(), String> {
    conn.execute("DELETE FROM article_concepts WHERE article_id = ?1", [article_id])
        .map_err(|err| err.to_string())?;
    for (concept_id, frequency, in_heading, salient, quotes) in mentions {
        let quotes_json = serde_json::to_string(quotes).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO article_concepts
                (article_id, concept_id, method, processing_version, frequency, in_heading, salient, quotes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                article_id,
                concept_id,
                VOCAB_MATCH,
                processing_version,
                frequency,
                if *in_heading { 1 } else { 0 },
                if *salient { 1 } else { 0 },
                quotes_json
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    for concept_id in tag_ids {
        conn.execute(
            "INSERT INTO article_concepts (article_id, concept_id, method, processing_version)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(article_id, concept_id, method) DO NOTHING",
            params![article_id, concept_id, FRONTMATTER_TAG, processing_version],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn delete_unmentioned_candidates(conn: &Connection) -> Result<usize, String> {
    let deleted = conn
        .execute(
            "DELETE FROM concepts
             WHERE status = 'candidate'
               AND id NOT IN (SELECT concept_id FROM chunk_concepts)
               AND id NOT IN (SELECT concept_id FROM article_concepts)",
            [],
        )
        .map_err(|err| err.to_string())?;
    Ok(deleted)
}

pub fn add_chunk_mention(
    conn: &Connection,
    chunk_id: i64,
    concept_id: i64,
    frequency: i64,
    method: &str,
    processing_version: &str,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO chunk_concepts (chunk_id, concept_id, frequency, method, processing_version)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(chunk_id, concept_id, method) DO UPDATE SET
            frequency = excluded.frequency, processing_version = excluded.processing_version",
        params![chunk_id, concept_id, frequency, method, processing_version],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn replace_links(
    conn: &Connection,
    article_id: i64,
    links: &[(String, String, String, String, Option<i64>, Option<String>)],
    processing_version: &str,
) -> Result<(), String> {
    conn.execute("DELETE FROM article_links WHERE article_id = ?1", [article_id])
        .map_err(|err| err.to_string())?;
    for (link_type, target, label, heading, target_id, target_path) in links {
        conn.execute(
            "INSERT INTO article_links (
                article_id, link_type, target, label, source_heading_path, resolved,
                target_article_id, target_article_path, extraction_method, processing_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(article_id, link_type, target, label) DO NOTHING",
            params![
                article_id,
                link_type,
                target,
                label,
                heading,
                if target_id.is_some() { 1 } else { 0 },
                target_id,
                target_path,
                MARKDOWN_AST,
                processing_version
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn append_stages(
    conn: &Connection,
    hashes: &BTreeMap<String, String>,
    stages: &[&str],
    model_version: &str,
    processing_version: &str,
) -> Result<(), String> {
    for (path, hash) in hashes {
        let prior: String = conn
            .query_row(
                "SELECT stages_completed FROM processing_state WHERE path = ?1",
                [path],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| "[]".to_string());
        let mut completed: Vec<String> = serde_json::from_str(&prior).unwrap_or_default();
        for stage in stages {
            if !completed.iter().any(|stored| stored == stage) {
                completed.push((*stage).to_string());
            }
        }
        completed.sort_by_key(|stage| stage.parse::<i32>().unwrap_or(0));
        let refs: Vec<&str> = completed.iter().map(String::as_str).collect();
        record_state(conn, path, hash, &refs, model_version, processing_version)?;
    }
    Ok(())
}

pub fn record_state(
    conn: &Connection,
    path: &str,
    content_hash: &str,
    stages: &[&str],
    model_version: &str,
    processing_version: &str,
) -> Result<(), String> {
    let stages_json = serde_json::to_string(stages).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "INSERT INTO processing_state
            (path, content_hash, stages_completed, schema_version, model_version, processing_version, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(path) DO UPDATE SET
            content_hash = excluded.content_hash, stages_completed = excluded.stages_completed,
            schema_version = excluded.schema_version, model_version = excluded.model_version,
            processing_version = excluded.processing_version, updated_at = excluded.updated_at",
        params![path, content_hash, stages_json, SCHEMA_VERSION, model_version, processing_version, utc_now()],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn load_state(conn: &Connection) -> Result<BTreeMap<String, (String, String, String)>, String> {
    let mut statement = conn
        .prepare("SELECT path, content_hash, schema_version, model_version, processing_version FROM processing_state")
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (path, hash, schema, model, version) = row.map_err(|err| err.to_string())?;
        out.insert(path, (hash, format!("{schema}|{model}|{version}"), String::new()));
    }
    Ok(out)
}

pub fn state_matches(conn: &Connection, path: &str, hash: &str, model: &str, version: &str) -> Result<bool, String> {
    let found: Option<(String, String, String)> = conn
        .query_row(
            "SELECT content_hash, model_version, processing_version FROM processing_state WHERE path = ?1",
            [path],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .ok();
    Ok(found.is_some_and(|(stored_hash, stored_model, stored_version)| {
        stored_hash == hash && stored_model == model && stored_version == version
    }))
}

pub fn delete_missing(conn: &Connection, keep: &[String]) -> Result<usize, String> {
    let existing = storage::list_article_paths(conn)?;
    let mut removed = 0;
    for article in existing {
        if !keep.iter().any(|path| path == &article.path) {
            conn.execute("DELETE FROM processing_state WHERE path = ?1", [&article.path])
                .map_err(|err| err.to_string())?;
            conn.execute("DELETE FROM articles WHERE id = ?1", [article.id])
                .map_err(|err| err.to_string())?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub struct StoredChunk {
    pub id: i64,
    pub article_id: i64,
    pub heading_path: String,
    pub text: String,
}

pub fn list_chunks(conn: &Connection) -> Result<Vec<StoredChunk>, String> {
    let mut statement = conn
        .prepare(
            "SELECT c.id, c.article_id, c.heading_path, c.text
             FROM chunks c JOIN articles a ON a.id = c.article_id
             ORDER BY a.path, c.position",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok(StoredChunk {
                id: row.get(0)?,
                article_id: row.get(1)?,
                heading_path: row.get(2)?,
                text: row.get(3)?,
            })
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())
}

pub fn set_embedding_index(conn: &Connection, chunk_id: i64, index: i64) -> Result<(), String> {
    conn.execute("UPDATE chunks SET embedding_index = ?1 WHERE id = ?2", params![index, chunk_id])
        .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn concept_details(conn: &Connection) -> Result<BTreeMap<i64, BTreeMap<String, crate::relationships::ConceptMentionStats>>, String> {
    let mut statement = conn
        .prepare(
            "SELECT ac.article_id, c.name, ac.method, ac.frequency, ac.in_heading, ac.salient, ac.quotes
             FROM article_concepts ac JOIN concepts c ON c.id = ac.concept_id
             WHERE c.status = 'approved'",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out: BTreeMap<i64, BTreeMap<String, crate::relationships::ConceptMentionStats>> = BTreeMap::new();
    let mut vocab_won: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for row in rows {
        let (article_id, name, method, frequency, in_heading, salient, quotes) = row.map_err(|err| err.to_string())?;
        let won = vocab_won.entry(article_id).or_default();
        let is_vocab = method == VOCAB_MATCH;
        if won.iter().any(|existing| existing == &name) && !is_vocab {
            continue;
        }
        if is_vocab {
            won.push(name.clone());
        }
        let quotes: Vec<String> = serde_json::from_str(&quotes).unwrap_or_default();
        out.entry(article_id).or_default().insert(
            name,
            crate::relationships::ConceptMentionStats {
                frequency,
                in_heading: in_heading != 0,
                salient: salient != 0,
                quotes,
            },
        );
    }
    Ok(out)
}

pub fn resolved_links(conn: &Connection) -> Result<Vec<crate::relationships::LinkEvidence>, String> {
    let mut statement = conn
        .prepare(
            "SELECT article_id, target_article_id, link_type, target, label
             FROM article_links WHERE resolved = 1 AND target_article_id IS NOT NULL ORDER BY id",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| {
            Ok(crate::relationships::LinkEvidence {
                article_id: row.get(0)?,
                target_article_id: row.get(1)?,
                link_type: row.get(2)?,
                target: row.get(3)?,
                label: row.get(4)?,
            })
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())
}

pub fn replace_relationships(conn: &Connection, records: &[RelationshipRecord]) -> Result<(), String> {
    conn.execute("DELETE FROM article_relationships", [])
        .map_err(|err| err.to_string())?;
    for record in records {
        let evidence = serde_json::to_string(&record.evidence).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO article_relationships
                (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.source_id,
                record.target_id,
                record.relationship_type,
                record.score,
                evidence,
                record.extraction_method,
                record.processing_version
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn replace_similarities(
    conn: &Connection,
    rows: &[(i64, i64, f64)],
    model_version: &str,
    processing_version: &str,
) -> Result<(), String> {
    conn.execute("DELETE FROM chunk_similarities", [])
        .map_err(|err| err.to_string())?;
    for (source, target, score) in rows {
        conn.execute(
            "INSERT INTO chunk_similarities
                (source_chunk_id, target_chunk_id, similarity, model_version, processing_version)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![source, target, score, model_version, processing_version],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn replace_pair_diagnostics(conn: &Connection, diagnostics: &[Value]) -> Result<(), String> {
    conn.execute("DELETE FROM pair_diagnostics", [])
        .map_err(|err| err.to_string())?;
    for row in diagnostics {
        let Some(map) = row.as_object() else {
            continue;
        };
        let source_id = map
            .get("source_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| "pair diagnostic missing source_id".to_string())?;
        let target_id = map
            .get("target_id")
            .and_then(Value::as_i64)
            .ok_or_else(|| "pair diagnostic missing target_id".to_string())?;
        let semantic_score = map
            .get("semantic_score")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let idf_weighted_jaccard = map
            .get("idf_weighted_jaccard")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let specific_shared = serde_json::to_string(
            map.get("specific_shared").unwrap_or(&Value::Array(vec![])),
        )
        .unwrap_or_else(|_| "[]".into());
        let generic_shared = serde_json::to_string(
            map.get("generic_shared").unwrap_or(&Value::Array(vec![])),
        )
        .unwrap_or_else(|_| "[]".into());
        let specific_idf_sum = map
            .get("specific_idf_sum")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let fired_rules = serde_json::to_string(
            map.get("fired_rules").unwrap_or(&Value::Array(vec![])),
        )
        .unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO pair_diagnostics (
                source_id, target_id, semantic_score, idf_weighted_jaccard,
                specific_shared, generic_shared, specific_idf_sum, fired_rules)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                source_id,
                target_id,
                semantic_score,
                idf_weighted_jaccard,
                specific_shared,
                generic_shared,
                specific_idf_sum,
                fired_rules,
            ],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn cache_get(conn: &Connection, model: &str, hash: &str) -> Result<Option<Vec<u8>>, String> {
    let found = conn
        .query_row(
            "SELECT vector FROM embedding_cache WHERE model_version = ?1 AND input_hash = ?2",
            params![model, hash],
            |row| row.get(0),
        )
        .ok();
    Ok(found)
}

pub fn cache_put(conn: &Connection, model: &str, hash: &str, dim: i64, vector: &[u8]) -> Result<(), String> {
    conn.execute(
        "INSERT INTO embedding_cache (input_hash, model_version, dim, vector, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(input_hash, model_version) DO NOTHING",
        params![hash, model, dim, vector, utc_now()],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn save_npy(path: &Path, rows: &[Vec<f32>]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    let cols = rows.first().map(Vec::len).unwrap_or(0);
    let mut header = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': ({}, {}), }}", rows.len(), cols);
    let prefix = 10;
    let padding = (16 - ((prefix + header.len() + 1) % 16)) % 16;
    header.push_str(&" ".repeat(padding));
    header.push('\n');
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x93NUMPY");
    bytes.push(1);
    bytes.push(0);
    let len = u16::try_from(header.len()).map_err(|_| "npy header is too long".to_string())?;
    bytes.extend_from_slice(&len.to_le_bytes());
    bytes.extend_from_slice(header.as_bytes());
    for row in rows {
        for value in row {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    fs::write(path, bytes).map_err(|err| format!("failed to write '{}': {err}", path.display()))
}

pub fn count_concepts(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT COUNT(*) FROM concepts", [], |row| row.get(0))
        .map_err(|err| err.to_string())
}

pub fn article_ids(conn: &Connection) -> Result<Vec<i64>, String> {
    let mut statement = conn.prepare("SELECT id FROM articles").map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())
}

pub fn rebuild_fts(conn: &Connection) -> Result<(), String> {
    conn.execute("DELETE FROM articles_fts", []).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO articles_fts(rowid, title, path) SELECT id, title, path FROM articles",
        [],
    )
    .map_err(|err| err.to_string())?;
    conn.execute("DELETE FROM chunks_fts", []).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO chunks_fts(rowid, heading_path, text) SELECT id, heading_path, text FROM chunks",
        [],
    )
    .map_err(|err| err.to_string())?;
    conn.execute("DELETE FROM concepts_fts", []).map_err(|err| err.to_string())?;
    conn.execute(
        "INSERT INTO concepts_fts(rowid, name, aliases)
         SELECT c.id, c.name, COALESCE(group_concat(a.alias, ' '), '')
         FROM concepts c LEFT JOIN concept_aliases a ON a.concept_id = c.id
         GROUP BY c.id",
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

#[allow(dead_code)]
fn _value_unused(value: Value) -> Value {
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::SCHEMA_SQL;

    fn memory_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        conn.execute_batch(SCHEMA_SQL).unwrap();
        conn
    }

    #[test]
    fn concept_aliases_replace_obsolete_and_reassigned_mappings() {
        let conn = memory_conn();
        conn.execute(
            "INSERT INTO concepts (id, name, category, status, created_at) VALUES (1, 'A', 'tech', 'approved', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO concepts (id, name, category, status, created_at) VALUES (2, 'B', 'tech', 'approved', 't')",
            [],
        )
        .unwrap();
        replace_concept_aliases(&conn, 1, &["kafka".into()]).unwrap();
        replace_concept_aliases(&conn, 2, &["streams".into()]).unwrap();
        replace_concept_aliases(&conn, 2, &["kafka".into()]).unwrap();
        let owner: i64 = conn
            .query_row(
                "SELECT concept_id FROM concept_aliases WHERE alias = 'kafka'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(owner, 2);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM concept_aliases", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
