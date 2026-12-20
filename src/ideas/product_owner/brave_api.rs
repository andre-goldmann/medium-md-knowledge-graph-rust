//! Brave Web Search for the live look.

use serde_json::Value;

use super::http_retry::{agent, classify_brave_status, with_retry, HttpError};
use super::web_hits::{RawHit, SearchIndex};

const ENDPOINT: &str = "https://api.search.brave.com/res/v1/web/search";

pub trait BraveSearch: Send + Sync {
    fn search(&self, query: &str, query_kind: super::idea_queries::QueryKind) -> Result<Vec<RawHit>, String>;
}

pub struct BraveClient {
    key: String,
}

impl BraveClient {
    pub fn from_key(key: Option<String>) -> Option<Self> {
        key.filter(|value| !value.trim().is_empty())
            .map(|key| Self { key })
    }

    pub fn search_query(&self, query: &str) -> Result<Vec<RawHit>, String> {
        with_retry(|| self.search_once(query))
    }

    fn search_once(&self, query: &str) -> Result<Vec<RawHit>, HttpError> {
        let response = agent()
            .get(ENDPOINT)
            .query("q", query)
            .query("count", "10")
            .header("X-Subscription-Token", &self.key)
            .header("Accept", "application/json")
            .call()
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .read_to_string()
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        if status >= 400 {
            return Err(classify_brave_status(status, &body));
        }
        parse_hits(&body).map_err(HttpError::Failed)
    }
}

impl BraveSearch for BraveClient {
    fn search(&self, query: &str, query_kind: super::idea_queries::QueryKind) -> Result<Vec<RawHit>, String> {
        let mut hits = self.search_query(query)?;
        for (rank, hit) in hits.iter_mut().enumerate() {
            hit.query_kind = query_kind;
            hit.index = SearchIndex::Brave;
            hit.rank = rank;
        }
        Ok(hits)
    }
}

fn parse_hits(body: &str) -> Result<Vec<RawHit>, String> {
    let payload: Value =
        serde_json::from_str(body).map_err(|err| format!("Brave returned unusable JSON: {err}"))?;
    let items = payload
        .pointer("/web/results")
        .or_else(|| payload.get("results"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Brave returned no web results".to_string())?;
    let mut hits = Vec::new();
    for item in items {
        let map = item.as_object().ok_or_else(|| "Brave result entries must be objects".to_string())?;
        let title = text_field(map, "title")?;
        let url = text_field(map, "url")?;
        let snippet = optional_field(map, "description")
            .or_else(|| optional_field(map, "snippet"))
            .unwrap_or_default();
        hits.push(RawHit {
            title,
            url,
            snippet,
            query_kind: super::idea_queries::QueryKind::IdeaName,
            index: SearchIndex::Brave,
            rank: 0,
        });
        if hits.len() >= 10 {
            break;
        }
    }
    Ok(hits)
}

fn text_field(map: &serde_json::Map<String, Value>, key: &str) -> Result<String, String> {
    match map.get(key).and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        _ => Err(format!("Brave result field '{key}' must be a non-empty string")),
    }
}

fn optional_field(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"web":{"results":[{"title":"Regal","url":"https://regal.example","description":"catalogs libraries"},{"title":"Shelf","url":"https://shelf.example","description":"books"}]}}"#;

    #[test]
    fn brave_hits_parse_from_a_web_search_response() {
        let hits = parse_hits(SAMPLE).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].url, "https://regal.example");
        assert_eq!(hits[0].snippet, "catalogs libraries");
    }
}