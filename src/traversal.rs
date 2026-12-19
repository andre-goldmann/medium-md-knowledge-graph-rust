//! Shortest path between articles.
//!
//! The walk stops at `max_hops` and never materializes a longer path. A
//! `SHARES_CONCEPT` edge, and a `RELATED_TO` edge whose only channel is a
//! generic concept, are left out. `SEMANTICALLY_SIMILAR` stays.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use rusqlite::{params_from_iter, Connection};
use serde_json::{json, Value};

use crate::relationships::{
    is_generic_concept, EXPLICIT_LINK, RELATED_TO, SEMANTICALLY_SIMILAR, SHARES_CONCEPT,
};
use crate::settings::TraversalSettings;
use crate::storage::{self, RelationshipRow};

const SHARED_CONCEPT: &str = "SHARED_CONCEPT";
const EVIDENCE_EXPLICIT_LINK: &str = "EXPLICIT_LINK";
const SEMANTIC_SIMILARITY: &str = "SEMANTIC_SIMILARITY";

#[derive(Clone, Debug, PartialEq)]
struct EdgeData {
    relationship_type: String,
    score: f64,
}

#[derive(Clone, Debug)]
pub struct ArticleGraph {
    nodes: BTreeSet<i64>,
    /// Undirected edge keyed by `(min_id, max_id)`. A later row overwrites.
    edges: BTreeMap<(i64, i64), EdgeData>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PathResult {
    pub nodes: Vec<i64>,
    pub edges: Vec<Value>,
    pub length: usize,
}

pub fn build_article_graph(
    conn: &Connection,
    generic_df_ratio: f64,
) -> Result<ArticleGraph, String> {
    let total_articles = storage::list_article_paths(conn)?.len();
    let degrees = concept_article_degrees(conn)?;
    let generic_ids: Vec<i64> = degrees
        .into_iter()
        .filter(|(_, degree)| {
            is_generic_concept(*degree as usize, total_articles, generic_df_ratio)
        })
        .map(|(id, _)| id)
        .collect();
    let generic_names = concept_names(conn, &generic_ids)?;
    let mut graph = ArticleGraph {
        nodes: BTreeSet::new(),
        edges: BTreeMap::new(),
    };
    for article in storage::list_article_paths(conn)? {
        graph.nodes.insert(article.id);
    }
    for rel in storage::list_relationships(conn)? {
        if !is_traversal_edge(&rel.relationship_type) {
            continue;
        }
        if is_generic_shortcut(&rel, &generic_names) {
            continue;
        }
        graph.nodes.insert(rel.source_id);
        graph.nodes.insert(rel.target_id);
        let key = edge_key(rel.source_id, rel.target_id);
        graph.edges.insert(
            key,
            EdgeData {
                relationship_type: rel.relationship_type,
                score: rel.score,
            },
        );
    }
    Ok(graph)
}

pub fn find_path(
    conn: &Connection,
    source_id: i64,
    target_id: i64,
    settings: &TraversalSettings,
    generic_df_ratio: f64,
) -> Result<Option<PathResult>, String> {
    let graph = build_article_graph(conn, generic_df_ratio)?;
    Ok(shortest_path(&graph, source_id, target_id, settings.max_hops))
}

fn shortest_path(
    graph: &ArticleGraph,
    source_id: i64,
    target_id: i64,
    max_hops: i64,
) -> Option<PathResult> {
    if !graph.nodes.contains(&source_id) || !graph.nodes.contains(&target_id) {
        return None;
    }
    if source_id == target_id {
        return Some(PathResult {
            nodes: vec![source_id],
            edges: Vec::new(),
            length: 0,
        });
    }
    let mut queue = VecDeque::from([(source_id, vec![source_id])]);
    let mut visited = BTreeSet::from([source_id]);
    while let Some((node, path)) = queue.pop_front() {
        let depth = path.len() - 1;
        if i64::try_from(depth).unwrap_or(i64::MAX) >= max_hops {
            continue;
        }
        for neighbor in neighbors(graph, node) {
            if neighbor == target_id {
                let nodes = {
                    let mut nodes = path.clone();
                    nodes.push(neighbor);
                    nodes
                };
                return Some(path_result(graph, nodes));
            }
            if visited.insert(neighbor) {
                let mut next = path.clone();
                next.push(neighbor);
                queue.push_back((neighbor, next));
            }
        }
    }
    None
}

fn path_result(graph: &ArticleGraph, nodes: Vec<i64>) -> PathResult {
    let mut edges = Vec::new();
    for pair in nodes.windows(2) {
        let left = pair[0];
        let right = pair[1];
        let data = graph
            .edges
            .get(&edge_key(left, right))
            .expect("path edge exists");
        edges.push(json!({
            "source_id": left,
            "target_id": right,
            "relationship_type": data.relationship_type,
            "score": data.score,
        }));
    }
    let length = nodes.len() - 1;
    PathResult { nodes, edges, length }
}

fn neighbors(graph: &ArticleGraph, node: i64) -> Vec<i64> {
    let mut found = Vec::new();
    for (&(left, right), _) in &graph.edges {
        if left == node {
            found.push(right);
        } else if right == node {
            found.push(left);
        }
    }
    found.sort_unstable();
    found
}

fn edge_key(left: i64, right: i64) -> (i64, i64) {
    if left <= right {
        (left, right)
    } else {
        (right, left)
    }
}

fn is_traversal_edge(relationship_type: &str) -> bool {
    relationship_type == EXPLICIT_LINK
        || relationship_type == RELATED_TO
        || relationship_type == SHARES_CONCEPT
        || relationship_type == SEMANTICALLY_SIMILAR
}

fn is_generic_shortcut(rel: &RelationshipRow, generic_names: &BTreeSet<String>) -> bool {
    match rel.relationship_type.as_str() {
        SHARES_CONCEPT => only_generic_shared_concepts(&rel.evidence, generic_names),
        RELATED_TO => related_to_only_generic(&rel.evidence, generic_names),
        _ => false,
    }
}

fn shared_concept_names(evidence: &[Value]) -> Vec<String> {
    evidence
        .iter()
        .filter(|item| item.get("type").and_then(Value::as_str) == Some(SHARED_CONCEPT))
        .filter_map(|item| item.get("concept").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

fn only_generic_shared_concepts(evidence: &[Value], generic_names: &BTreeSet<String>) -> bool {
    if generic_names.is_empty() {
        return false;
    }
    let names = shared_concept_names(evidence);
    if names.is_empty() {
        return false;
    }
    names.iter().all(|name| generic_names.contains(name))
}

fn related_to_only_generic(evidence: &[Value], generic_names: &BTreeSet<String>) -> bool {
    if generic_names.is_empty() {
        return false;
    }
    let has_other = evidence.iter().any(|item| {
        matches!(
            item.get("type").and_then(Value::as_str),
            Some(EVIDENCE_EXPLICIT_LINK | SEMANTIC_SIMILARITY)
        )
    });
    if has_other {
        return false;
    }
    only_generic_shared_concepts(evidence, generic_names)
}

fn concept_article_degrees(conn: &Connection) -> Result<Vec<(i64, i64)>, String> {
    let mut statement = conn
        .prepare(
            "SELECT concept_id, COUNT(DISTINCT article_id) AS degree
             FROM (
                 SELECT cc.concept_id, ch.article_id
                 FROM chunk_concepts cc
                 JOIN chunks ch ON ch.id = cc.chunk_id
                 JOIN concepts c ON c.id = cc.concept_id
                 WHERE c.status = 'approved'
                 UNION
                 SELECT ac.concept_id, ac.article_id
                 FROM article_concepts ac
                 JOIN concepts c ON c.id = ac.concept_id
                 WHERE c.status = 'approved'
             )
             GROUP BY concept_id",
        )
        .map_err(|err| err.to_string())?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())
}

fn concept_names(conn: &Connection, ids: &[i64]) -> Result<BTreeSet<String>, String> {
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!("SELECT name FROM concepts WHERE id IN ({placeholders})");
    let mut statement = conn.prepare(&sql).map_err(|err| err.to_string())?;
    let rows = statement
        .query_map(params_from_iter(ids.iter()), |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    rows.collect::<Result<BTreeSet<_>, _>>()
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TraversalSettings;
    use crate::storage::connect_memory;
    use rusqlite::params;

    fn insert_article(conn: &Connection, path: &str, title: &str) -> i64 {
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
             VALUES (?1, ?2, 'h', 't', 't')",
            params![path, title],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn insert_relationship(
        conn: &Connection,
        source: i64,
        target: i64,
        relationship_type: &str,
        evidence: &str,
    ) {
        conn.execute(
            "INSERT INTO article_relationships (
                source_id, target_id, relationship_type, score, evidence,
                extraction_method, processing_version
             ) VALUES (?1, ?2, ?3, 1.0, ?4, 'rule', 'v1')",
            params![source, target, relationship_type, evidence],
        )
        .unwrap();
    }

    #[test]
    fn find_path_stops_at_max_hops() {
        let conn = connect_memory().unwrap();
        let a = insert_article(&conn, "a.md", "A");
        let b = insert_article(&conn, "b.md", "B");
        let c = insert_article(&conn, "c.md", "C");
        let evidence = r#"[{"type":"SEMANTIC_SIMILARITY","score":0.9}]"#;
        insert_relationship(&conn, a, b, RELATED_TO, evidence);
        insert_relationship(&conn, b, c, RELATED_TO, evidence);
        let open = TraversalSettings { max_hops: 4 };
        let result = find_path(&conn, a, c, &open, 0.5).unwrap().unwrap();
        assert_eq!(result.nodes, vec![a, b, c]);
        assert_eq!(result.length, 2);
        assert!(result.length <= open.max_hops as usize);
        let tight = TraversalSettings {
            max_hops: result.length as i64 - 1,
        };
        assert!(find_path(&conn, a, c, &tight, 0.5).unwrap().is_none());
        let same = find_path(&conn, a, a, &tight, 0.5).unwrap().unwrap();
        assert_eq!(same.nodes, vec![a]);
        assert_eq!(same.length, 0);
        assert!(find_path(&conn, a, 99, &open, 0.5).unwrap().is_none());
    }

    #[test]
    fn a_concept_in_more_than_half_the_articles_is_a_generic_shortcut() {
        let conn = connect_memory().unwrap();
        let a = insert_article(&conn, "a.md", "A");
        let b = insert_article(&conn, "b.md", "B");
        let c = insert_article(&conn, "c.md", "C");
        conn.execute(
            "INSERT INTO concepts (name, category, status, created_at)
             VALUES ('Broad', 'topic', 'approved', 't')",
            [],
        )
        .unwrap();
        let concept_id = conn.last_insert_rowid();
        for article_id in [a, b] {
            conn.execute(
                "INSERT INTO article_concepts
                    (article_id, concept_id, method, processing_version)
                 VALUES (?1, ?2, 'frontmatter_tag', 'v1')",
                params![article_id, concept_id],
            )
            .unwrap();
        }
        let shared = r#"[{"type":"SHARED_CONCEPT","concept":"Broad"}]"#;
        insert_relationship(&conn, a, b, SHARES_CONCEPT, shared);
        let graph = build_article_graph(&conn, 0.5).unwrap();
        assert!(!graph.edges.contains_key(&edge_key(a, b)));
        let _ = c;
    }

    #[test]
    fn semantic_edges_survive_generic_concept_shortcuts() {
        let conn = connect_memory().unwrap();
        let a = insert_article(&conn, "a.md", "A");
        let b = insert_article(&conn, "b.md", "B");
        let c = insert_article(&conn, "c.md", "C");
        conn.execute(
            "INSERT INTO concepts (name, category, status, created_at)
             VALUES ('Topic', 'topic', 'approved', 't')",
            [],
        )
        .unwrap();
        let concept_id = conn.last_insert_rowid();
        for article_id in [a, b, c] {
            conn.execute(
                "INSERT INTO article_concepts
                    (article_id, concept_id, method, processing_version)
                 VALUES (?1, ?2, 'frontmatter_tag', 'v1')",
                params![article_id, concept_id],
            )
            .unwrap();
        }
        let shared = r#"[{"type":"SHARED_CONCEPT","concept":"Topic"}]"#;
        let semantic = r#"[{"type":"SEMANTIC_SIMILARITY","score":0.9,"source_section":"S","target_section":"T"}]"#;
        let shared_and_semantic = r#"[{"type":"SHARED_CONCEPT","concept":"Topic"},{"type":"SEMANTIC_SIMILARITY","score":0.9,"source_section":"S","target_section":"T"}]"#;
        insert_relationship(&conn, a, b, SHARES_CONCEPT, shared);
        insert_relationship(&conn, a, c, SHARES_CONCEPT, shared);
        insert_relationship(&conn, a, c, SEMANTICALLY_SIMILAR, semantic);
        insert_relationship(&conn, b, c, RELATED_TO, shared);
        insert_relationship(&conn, a, b, RELATED_TO, shared_and_semantic);

        let graph = build_article_graph(&conn, 0.5).unwrap();
        assert!(graph.edges.contains_key(&edge_key(a, c)));
        assert!(graph.edges.contains_key(&edge_key(a, b)));
        assert!(!graph.edges.contains_key(&edge_key(b, c)));
        let labels: BTreeSet<&str> = graph
            .edges
            .values()
            .map(|edge| edge.relationship_type.as_str())
            .collect();
        assert!(!labels.contains(SHARES_CONCEPT));
        assert!(labels.contains(SEMANTICALLY_SIMILAR));
        assert_eq!(
            graph.edges.get(&edge_key(a, c)).unwrap().relationship_type,
            SEMANTICALLY_SIMILAR
        );
        assert_eq!(
            graph.edges.get(&edge_key(a, b)).unwrap().relationship_type,
            RELATED_TO
        );
    }
}
