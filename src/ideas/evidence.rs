//! Load the graph rows the combination check needs.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;
use serde_json::Value;

use crate::combination::{
    self, EvidenceItem, ExplicitLink, RunArticle, SemanticEdge,
};

pub fn pair_index(
    conn: &Connection,
    articles: &[(i64, String)],
    similarity_threshold: f64,
    generic_df_ratio: f64,
    omitted_concepts: &BTreeSet<String>,
) -> Result<combination::PairEvidenceIndex, String> {
    let names = approved_names(conn)?;
    let run: Vec<RunArticle> = articles
        .iter()
        .map(|(id, path)| RunArticle {
            id: *id,
            path: path.clone(),
            concepts: names.get(id).cloned().unwrap_or_default(),
        })
        .collect();
    let graph_total = conn
        .query_row("SELECT COUNT(*) FROM articles", [], |row| row.get(0))
        .map_err(|err| err.to_string())?;
    let mut graph_df: BTreeMap<String, usize> = BTreeMap::new();
    for concepts in names.values() {
        for name in concepts {
            *graph_df.entry(name.clone()).or_insert(0) += 1;
        }
    }
    let run_ids: BTreeSet<i64> = articles.iter().map(|(id, _)| *id).collect();
    let links = load_links(conn)?
        .into_iter()
        .filter(|link| run_ids.contains(&link.article_id) && run_ids.contains(&link.target_article_id))
        .collect::<Vec<_>>();
    let semantic = load_semantic(conn)?
        .into_iter()
        .filter(|edge| run_ids.contains(&edge.source_id) && run_ids.contains(&edge.target_id))
        .collect::<Vec<_>>();
    Ok(combination::build_pair_evidence_index(
        &run,
        &graph_df,
        graph_total,
        &links,
        &semantic,
        similarity_threshold,
        generic_df_ratio,
        omitted_concepts,
    ))
}

fn approved_names(conn: &Connection) -> Result<BTreeMap<i64, BTreeSet<String>>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT ch.article_id, c.name
             FROM chunk_concepts cc
             JOIN chunks ch ON ch.id = cc.chunk_id
             JOIN concepts c ON c.id = cc.concept_id
             WHERE c.status = 'approved'
             UNION
             SELECT ac.article_id, c.name
             FROM article_concepts ac
             JOIN concepts c ON c.id = ac.concept_id
             WHERE c.status = 'approved'",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
        .map_err(|err| err.to_string())?;
    let mut names: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    for row in rows {
        let (id, name) = row.map_err(|err| err.to_string())?;
        names.entry(id).or_default().insert(name);
    }
    Ok(names)
}

fn load_links(conn: &Connection) -> Result<Vec<ExplicitLink>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT article_id, target_article_id FROM article_links
             WHERE resolved = 1 AND target_article_id IS NOT NULL ORDER BY id",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ExplicitLink {
                article_id: row.get(0)?,
                target_article_id: row.get(1)?,
            })
        })
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|err| err.to_string())
}

fn load_semantic(conn: &Connection) -> Result<Vec<SemanticEdge>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT source_id, target_id, score, evidence FROM article_relationships
             WHERE relationship_type = 'SEMANTICALLY_SIMILAR'",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .map_err(|err| err.to_string())?;
    let mut edges = Vec::new();
    for row in rows {
        let (source_id, target_id, score, evidence) = row.map_err(|err| err.to_string())?;
        let parsed: Value = serde_json::from_str(&evidence).unwrap_or(Value::Array(Vec::new()));
        let evidence = parsed
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| EvidenceItem {
                        source_section: item.get("source_section").and_then(Value::as_str).map(str::to_string),
                        target_section: item.get("target_section").and_then(Value::as_str).map(str::to_string),
                        score: item.get("score").and_then(Value::as_f64),
                    })
                    .collect()
            })
            .unwrap_or_default();
        edges.push(SemanticEdge {
            source_id,
            target_id,
            score,
            evidence,
        });
    }
    Ok(edges)
}
