//! The pass response the Agent returns: the project description, the
//! standing text alone, and the backlog.

use serde_json::Value;

use crate::ideas::model::parse_json_object;

const REQUIRED_KEYS: [&str; 3] = ["project_description", "standing", "backlog"];

#[derive(Clone, Debug, PartialEq)]
pub struct PassResponse {
    pub project_description: String,
    pub standing: String,
    pub backlog: String,
}

pub fn parse_response(text: &str) -> Result<PassResponse, String> {
    let payload = parse_json_object(text)?;
    let Some(map) = payload.as_object() else {
        return Err("the response is not a JSON object".to_string());
    };
    let missing: Vec<&str> = REQUIRED_KEYS
        .iter()
        .copied()
        .filter(|key| !map.contains_key(*key))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "the response has no '{}'",
            missing.join("', '")
        ));
    }
    let values = REQUIRED_KEYS
        .iter()
        .map(|key| required_text(map, key))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PassResponse {
        project_description: values[0].clone(),
        standing: values[1].clone(),
        backlog: values[2].clone(),
    })
}

fn required_text(
    map: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, String> {
    match map.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.clone()),
        Some(Value::String(_)) => Err(format!("'{key}' is empty")),
        Some(_) => Err(format!("'{key}' is not a string")),
        None => Err(format!("the response has no '{key}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESPONSE: &str = r##"{"project_description":"# Projektbeschreibung\n\n## Problem\nP\n\n## Ansatz\nA\n\n## Beurteilung\nB","standing":"B","backlog":"# Backlog\n1–18"}"##;

    #[test]
    fn a_fenced_response_parses_into_the_three_texts() {
        let parsed = parse_response(&format!("```json\n{RESPONSE}\n```")).unwrap();
        assert_eq!(parsed.standing, "B");
        assert!(parsed.project_description.starts_with("# Projektbeschreibung"));
        assert!(parsed.backlog.contains("1–18"));
    }

    #[test]
    fn a_missing_or_empty_or_non_string_field_is_refused() {
        assert!(parse_response(r#"{"standing":"B","backlog":"c"}"#)
            .unwrap_err()
            .contains("project_description"));
        assert!(parse_response(r#"{"project_description":"a","standing":" ","backlog":"c"}"#)
            .unwrap_err()
            .contains("standing"));
        assert!(parse_response(r#"{"project_description":"a","standing":"B","backlog":5}"#)
            .unwrap_err()
            .contains("backlog"));
        assert!(parse_response("not json at all").unwrap_err().contains("no JSON object"));
        assert!(parse_response("[]").unwrap_err().contains("no JSON object"));
    }
}
