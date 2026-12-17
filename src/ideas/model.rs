//! The Idea the model proposes, checked against the graph before anything is published.

use serde::{Deserialize, Serialize};
use serde_json::Value;

const REQUIRED_FIELDS: [&str; 12] = [
    "name",
    "pitch",
    "problem",
    "solution",
    "building_blocks",
    "target_group",
    "monetization",
    "mvp_scope",
    "effort",
    "rating",
    "rating_rationale",
    "articles",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BuildingBlock {
    pub name: String,
    pub url: String,
}

impl BuildingBlock {
    pub fn from_value(raw: &Value) -> Option<Self> {
        let Value::Object(map) = raw else {
            return None;
        };
        let name = map.get("name")?.as_str()?.trim();
        if name.is_empty() {
            return None;
        }
        let url = match map.get("url") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(url)) => url.trim().to_string(),
            Some(_) => return None,
        };
        Some(Self {
            name: name.to_string(),
            url,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairEvidence {
    pub article_a: String,
    pub article_b: String,
    pub kind: String,
    pub concept: Option<String>,
    pub link_target: Option<String>,
    pub source_section: Option<String>,
    pub target_section: Option<String>,
    pub score: Option<f64>,
}

impl PairEvidence {
    pub fn from_combination(item: &crate::combination::PairEvidence) -> Self {
        Self {
            article_a: item.article_a.clone(),
            article_b: item.article_b.clone(),
            kind: item.kind.clone(),
            concept: item.concept.clone(),
            link_target: item.link_target.clone(),
            source_section: item.source_section.clone(),
            target_section: item.target_section.clone(),
            score: item.score,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Idea {
    pub name: String,
    pub pitch: String,
    pub problem: String,
    pub solution: String,
    pub building_blocks: Vec<BuildingBlock>,
    pub target_group: String,
    pub monetization: String,
    pub mvp_scope: String,
    pub effort: String,
    pub rating: i64,
    pub rating_rationale: String,
    pub articles: Vec<String>,
    pub platform_fit: String,
    pub pair_evidence: Vec<PairEvidence>,
    pub builds_on: String,
}

impl Idea {
    pub fn is_combination(&self) -> bool {
        self.articles.len() >= 2
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilterHit {
    pub word: String,
    pub kind: String,
    pub concept: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidationOutcome {
    pub ideas: Vec<Idea>,
    pub dropped: Vec<(String, String)>,
    pub rejected_blocks: Vec<(String, String)>,
}

pub fn parse_json_object(text: &str) -> Result<Value, String> {
    let mut stripped = text.trim().to_string();
    if stripped.starts_with("```") {
        let fence = regex::Regex::new(r"^```[a-zA-Z0-9_-]*\s*").expect("fence");
        let close = regex::Regex::new(r"\s*```\s*$").expect("close fence");
        stripped = fence.replace(&stripped, "").into_owned();
        stripped = close.replace(&stripped, "").into_owned();
    }
    let start = stripped
        .find('{')
        .ok_or_else(|| "the response contains no JSON object".to_string())?;
    let mut decoder = serde_json::Deserializer::from_str(&stripped[start..]);
    let payload = Value::deserialize(&mut decoder)
        .map_err(|err| format!("the response is not valid JSON: {err}"))?;
    if !payload.is_object() {
        return Err("the response is not a JSON object".to_string());
    }
    Ok(payload)
}

pub fn parse_model_response(text: &str) -> Result<Value, String> {
    let payload = parse_json_object(text)?;
    match payload.get("ideas") {
        Some(Value::Array(_)) => (),
        Some(_) => return Err("the model response 'ideas' is not a list".to_string()),
        None => return Err("the model response JSON has no 'ideas' key".to_string()),
    }
    Ok(payload)
}

pub fn validate_ideas(
    raw_ideas: &[Value],
    available_articles: &[(String, String)],
    eligible_articles: Option<&std::collections::BTreeSet<String>>,
    article_texts: &std::collections::BTreeMap<String, String>,
) -> ValidationOutcome {
    let mut ideas = Vec::new();
    let mut dropped = Vec::new();
    let mut rejected_blocks = Vec::new();
    let mut seen_names: Vec<(String, String)> = Vec::new();
    for raw in raw_ideas {
        let Some(raw) = raw.as_object() else {
            dropped.push(("<unnamed>".into(), "missing a non-empty 'name'".into()));
            continue;
        };
        let Some(name) = clean_name(raw) else {
            dropped.push(("<unnamed>".into(), "missing a non-empty 'name'".into()));
            continue;
        };
        if let Some((_, prior)) = seen_names.iter().find(|(key, _)| key == &name.to_lowercase()) {
            dropped.push((
                name,
                format!("duplicates the Idea '{prior}' in this run"),
            ));
            continue;
        }
        seen_names.push((name.to_lowercase(), name.clone()));
        let missing: Vec<&str> = REQUIRED_FIELDS
            .iter()
            .copied()
            .filter(|key| !raw.contains_key(*key))
            .collect();
        if !missing.is_empty() {
            dropped.push((name, format!("missing field(s): {}", missing.join(", "))));
            continue;
        }
        let articles = clean_articles(raw);
        if articles.is_empty() {
            dropped.push((name, "cites no grounding article".into()));
            continue;
        }
        let unavailable: Vec<&str> = articles
            .iter()
            .filter(|path| !available_articles.iter().any(|(stored, _)| stored == *path))
            .map(String::as_str)
            .collect();
        if !unavailable.is_empty() {
            dropped.push((
                name,
                format!(
                    "cites an article the model was not given: {}",
                    unavailable.join(", ")
                ),
            ));
            continue;
        }
        if let Some(eligible) = eligible_articles {
            let outside: Vec<&str> = articles
                .iter()
                .filter(|path| !eligible.contains(*path))
                .map(String::as_str)
                .collect();
            if !outside.is_empty() {
                dropped.push((
                    name,
                    format!(
                        "cites an article outside the Concept filter: {}",
                        outside.join(", ")
                    ),
                ));
                continue;
            }
        }
        let Some(rating) = clean_rating(raw.get("rating")) else {
            dropped.push((
                name,
                format!(
                    "rating {} is not an integer from 1 to 5",
                    raw.get("rating").unwrap_or(&Value::Null)
                ),
            ));
            continue;
        };
        let (blocks, reasons) = validate_blocks(raw, &articles, article_texts);
        rejected_blocks.extend(reasons.into_iter().map(|reason| (name.clone(), reason)));
        ideas.push(Idea {
            name,
            pitch: text_field(raw, "pitch"),
            problem: text_field(raw, "problem"),
            solution: text_field(raw, "solution"),
            building_blocks: blocks,
            target_group: text_field(raw, "target_group"),
            monetization: text_field(raw, "monetization"),
            mvp_scope: text_field(raw, "mvp_scope"),
            effort: text_field(raw, "effort"),
            rating,
            rating_rationale: text_field(raw, "rating_rationale"),
            articles,
            platform_fit: text_field(raw, "platform_fit").trim().to_string(),
            pair_evidence: Vec::new(),
            builds_on: String::new(),
        });
    }
    ValidationOutcome {
        ideas,
        dropped,
        rejected_blocks,
    }
}

fn clean_name(raw: &serde_json::Map<String, Value>) -> Option<String> {
    let name = raw.get("name")?.as_str()?.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn clean_articles(raw: &serde_json::Map<String, Value>) -> Vec<String> {
    let Some(Value::Array(items)) = raw.get("articles") else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for item in items {
        if let Some(path) = item.as_str() {
            let path = path.trim();
            if !path.is_empty() && !paths.iter().any(|stored: &String| stored == path) {
                paths.push(path.to_string());
            }
        }
    }
    paths
}

fn clean_rating(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if value.is_boolean() {
        return None;
    }
    let rating = if let Some(rating) = value.as_i64() {
        rating
    } else if let Some(rating) = value.as_f64() {
        if rating.fract() != 0.0 {
            return None;
        }
        rating as i64
    } else {
        return None;
    };
    if (1..=5).contains(&rating) {
        Some(rating)
    } else {
        None
    }
}

fn validate_blocks(
    raw: &serde_json::Map<String, Value>,
    articles: &[String],
    article_texts: &std::collections::BTreeMap<String, String>,
) -> (Vec<BuildingBlock>, Vec<String>) {
    let Some(Value::Array(raw_blocks)) = raw.get("building_blocks") else {
        return (Vec::new(), Vec::new());
    };
    let grounding = articles
        .iter()
        .map(|path| article_texts.get(path).map(String::as_str).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut blocks = Vec::new();
    let mut reasons = Vec::new();
    for raw_block in raw_blocks {
        let Some(block) = BuildingBlock::from_value(raw_block) else {
            continue;
        };
        if !block.url.is_empty() && !grounding.contains(&block.url) {
            reasons.push(format!(
                "rejected building block '{}': repository URL '{}' does not appear in the grounding articles",
                block.name, block.url
            ));
            continue;
        }
        blocks.push(block);
    }
    (blocks, reasons)
}

fn text_field(raw: &serde_json::Map<String, Value>, key: &str) -> String {
    match raw.get(key) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => match other {
            Value::Number(number) => number.to_string(),
            Value::Bool(value) => value.to_string(),
            _ => other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn invented_repository_urls_are_rejected_and_repeated_names_are_dropped() {
        let raw = json!({
            "ideas": [
                {
                    "name": "Kept",
                    "pitch": "p",
                    "problem": "p",
                    "solution": "s",
                    "building_blocks": [
                        {"name": "Real", "url": "https://github.com/acme/real"},
                        {"name": "Invented", "url": "https://github.com/acme/nope"}
                    ],
                    "target_group": "t",
                    "monetization": "m",
                    "mvp_scope": "v",
                    "effort": "e",
                    "rating": 4,
                    "rating_rationale": "because",
                    "articles": ["a.md"],
                    "platform_fit": "helps the catalog"
                },
                {
                    "name": "kept",
                    "pitch": "p",
                    "problem": "p",
                    "solution": "s",
                    "building_blocks": [],
                    "target_group": "t",
                    "monetization": "m",
                    "mvp_scope": "v",
                    "effort": "e",
                    "rating": 3,
                    "rating_rationale": "because",
                    "articles": ["a.md"]
                }
            ]
        });
        let payload = parse_model_response(&format!("```json\n{raw}\n```")).unwrap();
        let texts = [("a.md".into(), "see https://github.com/acme/real".into())]
            .into_iter()
            .collect();
        let outcome = validate_ideas(
            payload["ideas"].as_array().unwrap(),
            &[("a.md".into(), "A".into())],
            None,
            &texts,
        );
        assert_eq!(outcome.ideas.len(), 1);
        assert_eq!(outcome.ideas[0].building_blocks.len(), 1);
        assert_eq!(outcome.rejected_blocks.len(), 1);
        assert!(outcome.dropped[0].1.contains("duplicates"));
    }
}
