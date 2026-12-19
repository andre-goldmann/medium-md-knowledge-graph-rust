//! Deterministic tools over the stored graph.
//!
//! Each tool refuses to run until `features.phase4_agent_tools` is true.

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::export::{self, ArticleRow};
use crate::search;
use crate::settings::Settings;
use crate::traversal;

const PHASE4_ERROR: &str =
    "Agent tools are disabled. Set features.phase4_agent_tools: true in settings.yaml.";

fn require_phase4(settings: &Settings) -> Result<(), String> {
    if settings.features.phase4_agent_tools {
        Ok(())
    } else {
        Err(PHASE4_ERROR.to_string())
    }
}

pub fn search_articles(
    conn: &Connection,
    settings: &Settings,
    query: &str,
    limit: i64,
) -> Result<Vec<Value>, String> {
    require_phase4(settings)?;
    search::search_articles(conn, query, limit)
}

pub fn search_concepts(
    conn: &Connection,
    settings: &Settings,
    query: &str,
    limit: i64,
) -> Result<Vec<Value>, String> {
    require_phase4(settings)?;
    search::search_concepts(conn, query, limit)
}

pub fn find_related_articles(
    conn: &Connection,
    settings: &Settings,
    article_id: i64,
    limit: i64,
) -> Result<Vec<Value>, String> {
    require_phase4(settings)?;
    let mut statement = conn
        .prepare(
            "SELECT partner.id, partner.path, partner.title, ar.score, ar.evidence
             FROM article_relationships ar
             JOIN articles partner ON partner.id = CASE
                 WHEN ar.source_id = ?1 THEN ar.target_id
                 ELSE ar.source_id
             END
             WHERE ar.relationship_type = 'RELATED_TO'
               AND (ar.source_id = ?1 OR ar.target_id = ?1)
             ORDER BY ar.score DESC, partner.path
             LIMIT ?2",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map(params![article_id, limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (target_id, target_path, target_title, score, evidence) =
            row.map_err(|err| err.to_string())?;
        let parsed: Value = serde_json::from_str(&evidence)
            .map_err(|err| format!("relationship evidence is not JSON: {err}"))?;
        out.push(json!({
            "target_id": target_id,
            "target_path": target_path,
            "target_title": target_title,
            "score": score,
            "evidence": parsed,
        }));
    }
    Ok(out)
}

pub fn find_path(
    conn: &Connection,
    settings: &Settings,
    source_id: i64,
    target_id: i64,
) -> Result<Option<Value>, String> {
    require_phase4(settings)?;
    let result = traversal::find_path(
        conn,
        source_id,
        target_id,
        &settings.traversal,
        settings.relationships.generic_df_ratio,
    )?;
    Ok(result.map(|path| {
        json!({
            "nodes": path.nodes,
            "edges": path.edges,
            "length": path.length,
        })
    }))
}

pub fn get_article_sections(
    conn: &Connection,
    settings: &Settings,
    article_id: i64,
) -> Result<Vec<Value>, String> {
    require_phase4(settings)?;
    let mut statement = conn
        .prepare(
            "SELECT id, position, heading_path, text, token_count
             FROM chunks WHERE article_id = ?1 ORDER BY position",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map(params![article_id], |row| {
            Ok(json!({
                "chunk_id": row.get::<_, i64>(0)?,
                "position": row.get::<_, i64>(1)?,
                "heading_path": row.get::<_, String>(2)?,
                "text": row.get::<_, String>(3)?,
                "token_count": row.get::<_, i64>(4)?,
            }))
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())
}

pub fn get_relationship_evidence(
    conn: &Connection,
    settings: &Settings,
    source_id: i64,
    target_id: i64,
) -> Result<Vec<Value>, String> {
    require_phase4(settings)?;
    let mut out = relationship_direction(conn, source_id, target_id)?;
    out.extend(relationship_direction(conn, target_id, source_id)?);
    Ok(out)
}

pub fn resolve_article_id(
    conn: &Connection,
    settings: &Settings,
    query: &str,
) -> Result<Option<i64>, String> {
    require_phase4(settings)?;
    let articles: Vec<ArticleRow> = export::list_articles(conn)?;
    Ok(export::find_article(&articles, query).map(|article| article.id))
}

pub fn full_text_search(
    conn: &Connection,
    settings: &Settings,
    query: &str,
    limit_per_kind: i64,
) -> Result<Value, String> {
    require_phase4(settings)?;
    search::search_entry_point(conn, query, limit_per_kind)
}

fn relationship_direction(
    conn: &Connection,
    source_id: i64,
    target_id: i64,
) -> Result<Vec<Value>, String> {
    let mut statement = conn
        .prepare(
            "SELECT source_id, target_id, relationship_type, score, evidence,
                    extraction_method, processing_version
             FROM article_relationships
             WHERE source_id = ?1 AND target_id = ?2
             ORDER BY score DESC",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map(params![source_id, target_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version) =
            row.map_err(|err| err.to_string())?;
        let parsed: Value = serde_json::from_str(&evidence)
            .map_err(|err| format!("relationship evidence is not JSON: {err}"))?;
        out.push(json!({
            "source_id": source_id,
            "target_id": target_id,
            "relationship_type": relationship_type,
            "score": score,
            "evidence": parsed,
            "extraction_method": extraction_method,
            "processing_version": processing_version,
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_store;
    use crate::storage::connect_memory;

    fn enabled() -> Settings {
        let mut settings = Settings::default();
        settings.features.phase4_agent_tools = true;
        settings
    }

    #[test]
    fn tools_refuse_when_phase4_is_off() {
        let conn = connect_memory().unwrap();
        let settings = Settings::default();
        assert!(!settings.features.phase4_agent_tools);
        let err = search_articles(&conn, &settings, "Kafka", 5).unwrap_err();
        assert!(err.contains("phase4_agent_tools"));
        assert!(find_path(&conn, &settings, 1, 2).unwrap_err().contains("phase4_agent_tools"));
    }

    #[test]
    fn tools_return_sections_related_articles_and_evidence() {
        let conn = connect_memory().unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES ('a.md', 'Article A', 'h', 't', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES ('b.md', 'Article B', 'h', 't', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (article_id, position, heading_path, text, token_count)
             VALUES (1, 0, 'Intro', 'Kafka brokers keep the log.', 5)",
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
            "INSERT INTO article_relationships (
                source_id, target_id, relationship_type, score, evidence,
                extraction_method, processing_version
             ) VALUES (1, 2, 'RELATED_TO', 0.8, ?1, 'rule', 'v1')",
            params![r#"[{"type":"SHARED_CONCEPT","concept":"Apache Kafka"}]"#],
        )
        .unwrap();
        graph_store::rebuild_fts(&conn).unwrap();
        let settings = enabled();

        let sections = get_article_sections(&conn, &settings, 1).unwrap();
        assert_eq!(sections[0]["heading_path"], "Intro");
        assert_eq!(sections[0]["token_count"], 5);

        let related_from_a = find_related_articles(&conn, &settings, 1, 5).unwrap();
        assert_eq!(related_from_a[0]["target_id"], 2);
        assert_eq!(related_from_a[0]["target_path"], "b.md");
        let related_from_b = find_related_articles(&conn, &settings, 2, 5).unwrap();
        assert_eq!(related_from_b[0]["target_id"], 1);
        assert_eq!(related_from_b[0]["target_path"], "a.md");
        let evidence = get_relationship_evidence(&conn, &settings, 1, 2).unwrap();
        assert_eq!(evidence[0]["relationship_type"], "RELATED_TO");
        assert_eq!(evidence[0]["evidence"][0]["concept"], "Apache Kafka");

        let hits = search_articles(&conn, &settings, "Kafka", 5).unwrap();
        assert!(hits.is_empty());
        let concepts = search_concepts(&conn, &settings, "Kafka", 5).unwrap();
        assert_eq!(concepts[0]["name"], "Apache Kafka");
        assert_eq!(resolve_article_id(&conn, &settings, "a.md").unwrap(), Some(1));

        let path = find_path(&conn, &settings, 1, 2).unwrap().unwrap();
        assert_eq!(path["length"], 1);
        assert_eq!(path["nodes"], json!([1, 2]));
    }
}
