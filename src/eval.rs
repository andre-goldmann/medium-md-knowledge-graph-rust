//! Precision, recall, and evidence quality on labeled article pairs.
//!
//! A pair is predicted related only when the graph stores `RELATED_TO`.
//! Pairs whose articles are missing from the database are skipped.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Debug, Deserialize)]
pub struct LabeledPair {
    pub source_path: String,
    pub target_path: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct EvalMetrics {
    pub precision: f64,
    pub recall: f64,
    pub evidence_quality: f64,
    pub pairs_evaluated: usize,
}

const POSITIVE_LABELS: [&str; 2] = ["strongly_related", "partially_related"];
const JUSTIFYING_TYPES: [&str; 3] = ["SEMANTIC_SIMILARITY", "SHARED_CONCEPT", "EXPLICIT_LINK"];

pub fn load_labeled_pairs(path: &Path) -> Result<Vec<LabeledPair>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read '{}': {err}", path.display()))?;
    let raw: Value = serde_yaml::from_str(&text)
        .map_err(|err| format!("labeled pairs file is not YAML: {err}"))?;
    let items = match raw {
        Value::Object(map) => map
            .get("pairs")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
        Value::Array(items) => Value::Array(items),
        _ => {
            return Err("labeled pairs file must contain a 'pairs' list".to_string());
        }
    };
    let Value::Array(items) = items else {
        return Err("labeled pairs file must contain a 'pairs' list".to_string());
    };
    items
        .into_iter()
        .map(|item| {
            serde_json::from_value(item).map_err(|err| format!("labeled pair is incomplete: {err}"))
        })
        .collect()
}

pub fn evaluate_pairs(conn: &Connection, pairs: &[LabeledPair]) -> Result<EvalMetrics, String> {
    let mut true_positive = 0usize;
    let mut false_positive = 0usize;
    let mut false_negative = 0usize;
    let mut quality_total = 0.0;
    let mut evaluated = 0usize;
    for pair in pairs {
        let Some(source_id) = article_id(conn, &pair.source_path)? else {
            continue;
        };
        let Some(target_id) = article_id(conn, &pair.target_path)? else {
            continue;
        };
        let (predicted, evidence) = predicted_related(conn, source_id, target_id)?;
        let gold_positive = POSITIVE_LABELS.contains(&pair.label.as_str());
        evaluated += 1;
        if predicted && gold_positive {
            true_positive += 1;
            quality_total += evidence_quality(&evidence);
        } else if predicted && !gold_positive {
            false_positive += 1;
        } else if !predicted && gold_positive {
            false_negative += 1;
        }
    }
    let precision = ratio(true_positive, true_positive + false_positive);
    let recall = ratio(true_positive, true_positive + false_negative);
    let evidence_quality = if true_positive == 0 {
        0.0
    } else {
        quality_total / true_positive as f64
    };
    Ok(EvalMetrics {
        precision,
        recall,
        evidence_quality,
        pairs_evaluated: evaluated,
    })
}

pub fn metrics_to_json(metrics: &EvalMetrics) -> Result<String, String> {
    serde_json::to_string_pretty(&json!({
        "precision": metrics.precision,
        "recall": metrics.recall,
        "evidence_quality": metrics.evidence_quality,
    }))
    .map_err(|err| err.to_string())
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}

fn article_id(conn: &Connection, path: &str) -> Result<Option<i64>, String> {
    let mut stmt = conn
        .prepare("SELECT id FROM articles WHERE path = ?1")
        .map_err(|err| err.to_string())?;
    let mut rows = stmt.query(params![path]).map_err(|err| err.to_string())?;
    match rows.next().map_err(|err| err.to_string())? {
        Some(row) => Ok(Some(row.get(0).map_err(|err| err.to_string())?)),
        None => Ok(None),
    }
}

fn predicted_related(
    conn: &Connection,
    source_id: i64,
    target_id: i64,
) -> Result<(bool, Vec<Value>), String> {
    let mut stmt = conn
        .prepare(
            "SELECT score, evidence FROM article_relationships
             WHERE relationship_type = 'RELATED_TO'
               AND ((source_id = ?1 AND target_id = ?2) OR (source_id = ?2 AND target_id = ?1))",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![source_id, target_id], |row| {
            Ok((row.get::<_, f64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| err.to_string())?;
    let mut best: Option<(f64, Vec<Value>)> = None;
    for row in rows {
        let (score, evidence) = row.map_err(|err| err.to_string())?;
        let parsed = match serde_json::from_str::<Value>(&evidence) {
            Ok(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        if best.as_ref().map(|(best_score, _)| score > *best_score).unwrap_or(true) {
            best = Some((score, parsed));
        }
    }
    Ok(match best {
        Some((_, evidence)) => (true, evidence),
        None => (false, Vec::new()),
    })
}

fn evidence_quality(evidence: &[Value]) -> f64 {
    if evidence.is_empty() {
        return 0.0;
    }
    let mut scored = 0usize;
    for item in evidence {
        if item
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| JUSTIFYING_TYPES.contains(&kind))
        {
            scored += 1;
        }
        if item.get("score").is_some_and(|value| !value.is_null()) {
            scored += 1;
        }
    }
    (scored as f64 / evidence.len() as f64).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::connect_memory;

    #[test]
    fn eval_counts_related_to_and_skips_missing_articles() {
        let conn = connect_memory().unwrap();
        for (id_path, title) in [
            ("one.md", "One"),
            ("two.md", "Two"),
            ("three.md", "Three"),
        ] {
            conn.execute(
                "INSERT INTO articles (path, title, content_hash, created_at, updated_at)
                 VALUES (?1, ?2, 'h', 't', 't')",
                params![id_path, title],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO article_relationships
             (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
             VALUES (1, 2, 'RELATED_TO', 0.8, ?1, 'rules', 'v4')",
            params![r#"[{"type":"SHARED_CONCEPT","concept":"Rust"},{"type":"RULE","rules":["R1"]}]"#],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_relationships
             (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
             VALUES (2, 3, 'RELATED_TO', 0.2, '[]', 'rules', 'v4')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_relationships
             (source_id, target_id, relationship_type, score, evidence, extraction_method, processing_version)
             VALUES (1, 3, 'SHARES_CONCEPT', 0.9, '[]', 'concept_overlap', 'v4')",
            [],
        )
        .unwrap();

        let pairs = vec![
            pair("one.md", "two.md", "strongly_related"),
            pair("one.md", "three.md", "partially_related"),
            pair("two.md", "three.md", "unrelated"),
            pair("missing.md", "one.md", "strongly_related"),
        ];
        let metrics = evaluate_pairs(&conn, &pairs).unwrap();
        assert_eq!(metrics.pairs_evaluated, 3);
        assert!((metrics.precision - 0.5).abs() < 1e-9);
        assert!((metrics.recall - 0.5).abs() < 1e-9);
        assert!((metrics.evidence_quality - 0.5).abs() < 1e-9);
        let json = metrics_to_json(&metrics).unwrap();
        assert!(json.contains("\"precision\": 0.5"));
        assert!(!json.contains("pairs_evaluated"));
    }

    fn pair(source: &str, target: &str, label: &str) -> LabeledPair {
        LabeledPair {
            source_path: source.to_string(),
            target_path: target.to_string(),
            label: label.to_string(),
        }
    }
}
