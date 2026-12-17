//! Markdown renderers for concept pages and related-article reports.

use serde_json::Value;

use super::{ArticleRow, ExportBundle, RelatedEdge};

const RELATIONSHIP_ORDER: [&str; 4] = [
    "RELATED_TO",
    "SHARES_CONCEPT",
    "SEMANTICALLY_SIMILAR",
    "LINKS_TO",
];

fn heading(relationship_type: &str) -> &str {
    match relationship_type {
        "RELATED_TO" => "Related articles (RELATED_TO)",
        "SHARES_CONCEPT" => "Shared concepts (SHARES_CONCEPT)",
        "SEMANTICALLY_SIMILAR" => "Semantically similar (SEMANTICALLY_SIMILAR)",
        "LINKS_TO" => "Explicit links (LINKS_TO)",
        _ => relationship_type,
    }
}

pub fn render_concept_page(
    name: &str,
    category: &str,
    status: &str,
    aliases: &[String],
    articles: &[(i64, String, String)],
    article_targets: &[(i64, String)],
) -> String {
    let mut lines = vec![
        "---".to_string(),
        format!("title: \"{name}\""),
        "type: concept".to_string(),
        format!("category: {category}"),
    ];
    if !aliases.is_empty() {
        lines.push("aliases:".to_string());
        lines.extend(aliases.iter().map(|alias| format!("  - {alias}")));
    }
    lines.push("---".to_string());
    lines.push(String::new());
    lines.push(format!("# {name}"));
    lines.push(String::new());
    lines.push(format!("- Category: {category}"));
    lines.push(format!("- Status: {status}"));
    if !aliases.is_empty() {
        lines.push(format!("- Aliases: {}", aliases.join(", ")));
    }
    lines.push(String::new());
    lines.push("## Articles".to_string());
    if articles.is_empty() {
        lines.push("- No articles mention this concept yet.".to_string());
    } else {
        for (id, path, title) in articles {
            let target = target_or(article_targets, *id, path);
            let display = if title.is_empty() { path } else { title };
            lines.push(format!("- [[{target}|{display}]]"));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

pub fn render_related_report(
    article: &ArticleRow,
    edges: &[RelatedEdge],
    top_n: usize,
    bundle: &ExportBundle,
) -> String {
    let title = if article.title.is_empty() {
        article.path.as_str()
    } else {
        article.title.as_str()
    };
    let mut lines = vec![format!("# Related articles: {title}"), String::new()];
    if edges.is_empty() {
        lines.push("No related articles found.".to_string());
        lines.push(String::new());
        return lines.join("\n");
    }
    for relationship_type in RELATIONSHIP_ORDER {
        let group: Vec<&RelatedEdge> = edges
            .iter()
            .filter(|edge| edge.relationship_type == relationship_type)
            .take(top_n)
            .collect();
        if group.is_empty() {
            continue;
        }
        lines.push(format!("## {}", heading(relationship_type)));
        for edge in group {
            let Some(other) = bundle.article(edge.partner(article.id)) else {
                continue;
            };
            let other_link = wiki_link(other, &bundle.source_article_targets);
            for item in &edge.evidence {
                if item.get("type").and_then(Value::as_str) == Some("GENERIC_CONCEPTS_IGNORED") {
                    continue;
                }
                lines.push(evidence_line(edge, item, &other_link, bundle));
            }
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

pub fn wiki_link(article: &ArticleRow, article_targets: &[(i64, String)]) -> String {
    let display = if article.title.is_empty() {
        article.path.as_str()
    } else {
        article.title.as_str()
    };
    let target = target_or(article_targets, article.id, &article.path);
    format!("[[{target}|{display}]]")
}

pub fn evidence_line(
    edge: &RelatedEdge,
    item: &Value,
    other_link: &str,
    bundle: &ExportBundle,
) -> String {
    let score = format!("{:.2}", edge.score);
    let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "RULE" => {
            let rules = string_list(item, "rules");
            let rules = if rules.is_empty() {
                "no rule".to_string()
            } else {
                rules.join(", ")
            };
            format!(
                "- {other_link} — score {score} — rules: `{rules}` (semantic {:.2}, IDF sum {:.2}, {} specific shared concepts)",
                number(item, "semantic_score"),
                number(item, "specific_idf_sum"),
                integer(item, "specific_shared_concepts")
            )
        }
        "EXPLICIT_LINK" => format!(
            "- {other_link} — score {score} — {} \"{}\" -> {}",
            text(item, "link_type", "link"),
            text(item, "label", ""),
            text(item, "target", "")
        ),
        "SHARED_CONCEPT" => {
            let concept_name = text(item, "concept", "");
            let mut line = format!(
                "- {other_link} — score {score} — shares concept {}",
                concept_link(&concept_name, bundle)
            );
            let source_quotes = string_list(item, "source_quotes");
            let target_quotes = string_list(item, "target_quotes");
            if let Some(quote) = source_quotes.first().or(target_quotes.first()) {
                line.push_str(&format!(" — quote: \"{quote}\""));
            }
            line
        }
        "SEMANTIC_SIMILARITY" => format!(
            "- {other_link} — score {score} — \"{}\" <-> \"{}\" (similarity {:.2})",
            text(item, "source_section", ""),
            text(item, "target_section", ""),
            number(item, "score")
        ),
        "GENERIC_CONCEPTS_IGNORED" => format!(
            "- {other_link} — score {score} — generic concepts ignored: {}",
            string_list(item, "concepts").join(", ")
        ),
        _ => format!("- {other_link} — score {score}"),
    }
}

pub fn concept_link(name: &str, bundle: &ExportBundle) -> String {
    let slug = bundle
        .concept_slug_by_name
        .iter()
        .find(|(concept, _)| concept == name)
        .map(|(_, slug)| slug.clone())
        .unwrap_or_else(|| super::names::slugify(name));
    format!("[[concepts/{slug}|{name}]]")
}

pub fn target_or(targets: &[(i64, String)], id: i64, path: &str) -> String {
    targets
        .iter()
        .find(|(article_id, _)| *article_id == id)
        .map(|(_, target)| target.clone())
        .unwrap_or_else(|| super::names::source_wiki_target(path))
}

fn text<'a>(item: &'a Value, key: &str, default: &'a str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or(default)
}

fn number(item: &Value, key: &str) -> f64 {
    item.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn integer(item: &Value, key: &str) -> i64 {
    item.get(key)
        .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|number| number as i64)))
        .unwrap_or(0)
}

fn string_list(item: &Value, key: &str) -> Vec<String> {
    item.get(key)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub fn yaml_str(value: &str) -> String {
    if value.is_empty() || value.chars().any(|ch| ":#[]{}\"'*&!|>%@`".contains(ch)) {
        format!(
            "\"{}\"",
            value.replace('\\', "\\\\").replace('"', "\\\"")
        )
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{ArticleRow, ExportBundle, RelatedEdge};
    use serde_json::json;

    fn article(id: i64, path: &str, title: &str) -> ArticleRow {
        ArticleRow {
            id,
            path: path.to_string(),
            title: title.to_string(),
            author: String::new(),
            source_url: String::new(),
            published_at: String::new(),
            content_hash: "hash".into(),
            reading_time: String::new(),
            post_id: String::new(),
            email_digest_subject: String::new(),
        }
    }

    #[test]
    fn related_report_groups_each_type_before_applying_top_n() {
        let source = article(1, "alpha.md", "Alpha");
        let bundle = ExportBundle {
            articles: vec![source.clone(), article(2, "beta.md", "Beta")],
            article_targets: vec![(1, "articles/alpha".into()), (2, "articles/beta".into())],
            source_article_targets: vec![
                (1, "articles/alpha".into()),
                (2, "articles/beta".into()),
            ],
            report_basenames: vec![(1, "alpha".into()), (2, "beta".into())],
            concept_slug_by_name: vec![("Apache Kafka".into(), "apache-kafka".into())],
            concept_files: vec![(7, "Apache Kafka".into(), "apache-kafka".into())],
        };
        let edges = vec![
            RelatedEdge {
                source_id: 1,
                target_id: 2,
                relationship_type: "RELATED_TO".into(),
                score: 0.91,
                evidence: vec![json!({"type": "RULE", "rules": ["explicit_link"], "semantic_score": 0.2, "specific_idf_sum": 1.5, "specific_shared_concepts": 2})],
                extraction_method: "rules".into(),
            },
            RelatedEdge {
                source_id: 1,
                target_id: 2,
                relationship_type: "RELATED_TO".into(),
                score: 0.2,
                evidence: vec![json!({"type": "GENERIC_CONCEPTS_IGNORED", "concepts": ["Rust"]})],
                extraction_method: "rules".into(),
            },
            RelatedEdge {
                source_id: 1,
                target_id: 2,
                relationship_type: "SHARES_CONCEPT".into(),
                score: 0.4,
                evidence: vec![json!({"type": "SHARED_CONCEPT", "concept": "Apache Kafka", "source_quotes": ["Kafka brokers"]})],
                extraction_method: "concept".into(),
            },
        ];
        let report = render_related_report(&source, &edges, 1, &bundle);
        assert!(report.starts_with("# Related articles: Alpha\n"));
        assert!(report.contains("## Related articles (RELATED_TO)"));
        assert!(report.contains("## Shared concepts (SHARES_CONCEPT)"));
        assert!(report.contains("shares concept [[concepts/apache-kafka|Apache Kafka]]"));
        assert!(report.contains("quote: \"Kafka brokers\""));
        assert!(!report.contains("generic concepts ignored"));
        assert_eq!(report.matches("## ").count(), 2);
    }
}
