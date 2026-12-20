//! Firecrawl search for the live look fallback chain (hits only, no scrape).

use serde_json::{json, Value};

use super::http_retry::{agent, classify_firecrawl_status, with_retry, HttpError};
use super::idea_queries::QueryKind;
use super::web_hits::{RawHit, SearchIndex};

const ENDPOINT: &str = "https://api.firecrawl.dev/v2/search";

pub trait FirecrawlSearch: Send + Sync {
    fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String>;
}

pub struct FirecrawlClient {
    key: String,
}

impl FirecrawlClient {
    pub fn from_key(key: Option<String>) -> Option<Self> {
        key.filter(|value| !value.trim().is_empty())
            .map(|key| Self { key })
    }

    fn search_once(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, HttpError> {
        let response = agent()
            .post(ENDPOINT)
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send_json(json!({
                "query": query,
                "limit": 10,
                "sources": [{"type": "web"}],
                "lane": "instant",
            }))
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .into_body()
            .read_to_string()
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        if status >= 400 {
            return Err(classify_firecrawl_status(status, &body));
        }
        let mut hits = parse_hits(&body).map_err(HttpError::Failed)?;
        for (rank, hit) in hits.iter_mut().enumerate() {
            hit.query_kind = query_kind;
            hit.index = SearchIndex::Firecrawl;
            hit.rank = rank;
        }
        Ok(hits)
    }
}

impl FirecrawlSearch for FirecrawlClient {
    fn search(&self, query: &str, query_kind: QueryKind) -> Result<Vec<RawHit>, String> {
        with_retry(|| self.search_once(query, query_kind))
    }
}

fn parse_hits(body: &str) -> Result<Vec<RawHit>, String> {
    let payload: Value = serde_json::from_str(body)
        .map_err(|err| format!("Firecrawl returned unusable JSON: {err}"))?;
    let items = payload
        .pointer("/data/web")
        .or_else(|| payload.pointer("/data"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Firecrawl returned no web results".to_string())?;
    let mut hits = Vec::new();
    for item in items {
        let map = item
            .as_object()
            .ok_or_else(|| "Firecrawl result entries must be objects".to_string())?;
        let title = optional_field(map, "title").unwrap_or_else(|| "untitled".into());
        let url = text_field(map, "url")?;
        let snippet = optional_field(map, "description")
            .or_else(|| optional_field(map, "snippet"))
            .unwrap_or_default();
        hits.push(RawHit {
            title,
            url,
            snippet,
            query_kind: QueryKind::IdeaName,
            index: SearchIndex::Firecrawl,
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
        _ => Err(format!("Firecrawl result field '{key}' must be a non-empty string")),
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

    const SAMPLE: &str =
        r#"{"success":true,"data":{"web":[{"title":"Regal","url":"https://regal.example","description":"catalogs"}]}}"#;

    #[test]
    fn firecrawl_hits_parse_from_a_search_response() {
        let hits = parse_hits(SAMPLE).unwrap();
        assert_eq!(hits[0].url, "https://regal.example");
    }
}