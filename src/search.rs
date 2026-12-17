//! FTS5 entry-point search across articles, chunks, and concepts.
//!
//! The query is the same quoted OR chain the Python CLI sends to `MATCH`.

use rusqlite::{params, Connection};
use serde_json::{json, Value};

pub fn search_entry_point(
    conn: &Connection,
    query: &str,
    limit_per_kind: i64,
) -> Result<Value, String> {
    Ok(json!({
        "articles": search_articles(conn, query, limit_per_kind)?,
        "chunks": search_chunks(conn, query, limit_per_kind)?,
        "concepts": search_concepts(conn, query, limit_per_kind)?,
    }))
}

pub fn search_json(conn: &Connection, query: &str, limit_per_kind: i64) -> Result<String, String> {
    serde_json::to_string_pretty(&search_entry_point(conn, query, limit_per_kind)?)
        .map_err(|err| err.to_string())
}

fn fts_query_term(query: &str) -> String {
    let tokens: Vec<String> = query
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .map(|token| format!("\"{}\"", token.replace('"', "")))
        .collect();
    if tokens.is_empty() {
        "\"\"".to_string()
    } else {
        tokens.join(" OR ")
    }
}

pub(crate) fn search_articles(conn: &Connection, query: &str, limit: i64) -> Result<Vec<Value>, String> {
    let term = fts_query_term(query);
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.path, a.title, bm25(articles_fts) AS rank
             FROM articles_fts
             JOIN articles a ON a.id = articles_fts.rowid
             WHERE articles_fts MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![term, limit], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "path": row.get::<_, String>(1)?,
                "title": row.get::<_, String>(2)?,
                "rank": row.get::<_, f64>(3)?,
            }))
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

fn search_chunks(conn: &Connection, query: &str, limit: i64) -> Result<Vec<Value>, String> {
    let term = fts_query_term(query);
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.article_id, a.path AS article_path, c.heading_path, c.text,
                    bm25(chunks_fts) AS rank
             FROM chunks_fts
             JOIN chunks c ON c.id = chunks_fts.rowid
             JOIN articles a ON a.id = c.article_id
             WHERE chunks_fts MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![term, limit], |row| {
            Ok(json!({
                "chunk_id": row.get::<_, i64>(0)?,
                "article_id": row.get::<_, i64>(1)?,
                "article_path": row.get::<_, String>(2)?,
                "heading_path": row.get::<_, String>(3)?,
                "text": row.get::<_, String>(4)?,
                "rank": row.get::<_, f64>(5)?,
            }))
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

pub(crate) fn search_concepts(conn: &Connection, query: &str, limit: i64) -> Result<Vec<Value>, String> {
    let term = fts_query_term(query);
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.name, c.category, c.status, bm25(concepts_fts) AS rank
             FROM concepts_fts
             JOIN concepts c ON c.id = concepts_fts.rowid
             WHERE concepts_fts MATCH ?1
             ORDER BY rank
             LIMIT ?2",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(params![term, limit], |row| {
            Ok(json!({
                "id": row.get::<_, i64>(0)?,
                "name": row.get::<_, String>(1)?,
                "category": row.get::<_, String>(2)?,
                "status": row.get::<_, String>(3)?,
                "rank": row.get::<_, f64>(4)?,
            }))
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

fn db_err(err: impl ToString) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_store;
    use crate::storage::connect_memory;

    #[test]
    fn search_returns_article_chunk_and_concept_hits() {
        let conn = connect_memory().unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES ('streaming-data-with-apache-kafka.md', 'Streaming Data with Apache Kafka', 'h', 't', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (article_id, position, heading_path, text, token_count)
             VALUES (1, 0, 'Brokers', 'Kafka brokers keep the log.', 5)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO concepts (name, category, status, created_at)
             VALUES ('Apache Kafka', 'technology', 'approved', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO concept_aliases (concept_id, alias) VALUES (1, 'Kafka')",
            [],
        )
        .unwrap();
        graph_store::rebuild_fts(&conn).unwrap();

        let results = search_entry_point(&conn, "Kafka", 5).unwrap();
        let articles = results["articles"].as_array().unwrap();
        assert!(articles.iter().any(|hit| {
            hit["path"].as_str().unwrap().contains("kafka")
                || hit["title"].as_str().unwrap().to_ascii_lowercase().contains("kafka")
        }));
        assert_eq!(results["chunks"][0]["heading_path"], "Brokers");
        assert_eq!(results["concepts"][0]["name"], "Apache Kafka");
        assert_eq!(results["concepts"][0]["status"], "approved");

        let empty = search_entry_point(&conn, "not-in-the-corpus", 5).unwrap();
        assert!(empty["articles"].as_array().unwrap().is_empty());
        assert!(empty["chunks"].as_array().unwrap().is_empty());
        assert!(empty["concepts"].as_array().unwrap().is_empty());
    }

    #[test]
    fn quoted_or_chain_drops_embedded_quotes() {
        assert_eq!(fts_query_term("  Kafka \"brokers\" "), "\"Kafka\" OR \"brokers\"");
        assert_eq!(fts_query_term("   "), "\"\"");
    }
}
