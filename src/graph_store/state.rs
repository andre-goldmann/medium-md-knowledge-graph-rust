//! Which pipeline stages have finished for each Article path.
//! Graph mutations live in the parent module; this file only records completion.

use std::collections::BTreeMap;

use rusqlite::{params, Connection};

use super::{utc_now, SCHEMA_VERSION};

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
        params![
            path,
            content_hash,
            stages_json,
            SCHEMA_VERSION,
            model_version,
            processing_version,
            utc_now()
        ],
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
