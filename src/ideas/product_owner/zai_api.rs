//! z.ai Standard Tool API: web-search and web-reader for the live look.

use serde_json::{json, Value};

use super::http_retry::{agent, classify_status, with_retry, HttpError};
use super::web_hits::{trim_excerpt, SearchIndex};

const SEARCH_URL: &str = "https://api.z.ai/api/paas/v4/web_search";
const READER_URL: &str = "https://api.z.ai/api/paas/v4/reader";

pub trait ZaiWebSearch {
    fn search(&self, query: &str, query_kind: super::idea_queries::QueryKind) -> Result<Vec<super::web_hits::RawHit>, String>;
}

pub trait ZaiWebReader {
    fn read(&self, url: &str) -> Result<PageRead, String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageRead {
    pub title: String,
    pub url: String,
    pub excerpt: String,
}

pub struct ZaiClient {
    key: String,
}

impl ZaiClient {
    pub fn from_key(key: Option<String>) -> Option<Self> {
        key.filter(|value| !value.trim().is_empty())
            .map(|key| Self { key })
    }

    pub fn post_json(&self, url: &str, body: Value) -> Result<String, HttpError> {
        let response = agent()
            .post(url)
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .send_json(body)
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        let status = response.status().as_u16();
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|err| HttpError::Unavailable(err.to_string()))?;
        if status >= 400 {
            return Err(classify_status(status, &text));
        }
        Ok(text)
    }
}

impl ZaiWebSearch for ZaiClient {
    fn search(&self, query: &str, query_kind: super::idea_queries::QueryKind) -> Result<Vec<super::web_hits::RawHit>, String> {
        with_retry(|| self.search_once(query, query_kind))
    }
}

impl ZaiClient {
    fn search_once(&self, query: &str, query_kind: super::idea_queries::QueryKind) -> Result<Vec<super::web_hits::RawHit>, HttpError> {
        let body = json!({
            "search_engine": "search-prime",
            "search_query": query,
            "count": 10,
        });
        let text = self.post_json(SEARCH_URL, body)?;
        let mut hits = parse_search_hits(&text).map_err(HttpError::Failed)?;
        for (rank, hit) in hits.iter_mut().enumerate() {
            hit.query_kind = query_kind;
            hit.index = SearchIndex::Zai;
            hit.rank = rank;
        }
        Ok(hits)
    }
}

impl ZaiWebReader for ZaiClient {
    fn read(&self, url: &str) -> Result<PageRead, String> {
        with_retry(|| self.read_once(url))
    }
}

impl ZaiClient {
    fn read_once(&self, url: &str) -> Result<PageRead, HttpError> {
        let body = json!({
            "url": url,
            "timeout": 15,
            "return_format": "text",
            "retain_images": false,
        });
        let text = self.post_json(READER_URL, body)?;
        parse_page_read(&text, url).map_err(HttpError::Failed)
    }
}

fn parse_search_hits(body: &str) -> Result<Vec<super::web_hits::RawHit>, String> {
    let payload: Value =
        serde_json::from_str(body).map_err(|err| format!("z.ai search returned unusable JSON: {err}"))?;
    let items = payload
        .get("search_result")
        .and_then(Value::as_array)
        .ok_or_else(|| "z.ai search returned no search_result".to_string())?;
    let mut hits = Vec::new();
    for item in items {
        let map = item
            .as_object()
            .ok_or_else(|| "z.ai search_result entries must be objects".to_string())?;
        let title = text_field(map, "title")?;
        let url = text_field(map, "link").or_else(|_| text_field(map, "url"))?;
        let snippet = optional_field(map, "content").unwrap_or_default();
        hits.push(super::web_hits::RawHit {
            title,
            url,
            snippet,
            query_kind: super::idea_queries::QueryKind::IdeaName,
            index: SearchIndex::Zai,
            rank: 0,
        });
        if hits.len() >= 10 {
            break;
        }
    }
    Ok(hits)
}

fn parse_page_read(body: &str, url: &str) -> Result<PageRead, String> {
    let payload: Value =
        serde_json::from_str(body).map_err(|err| format!("z.ai reader returned unusable JSON: {err}"))?;
    let result = payload
        .get("reader_result")
        .and_then(Value::as_object)
        .ok_or_else(|| "z.ai reader returned no reader_result".to_string())?;
    let title = optional_field(result, "title").unwrap_or_default();
    let content = optional_field(result, "content").unwrap_or_default();
  Ok(PageRead {
        title,
        url: optional_field(result, "url").unwrap_or_else(|| url.to_string()),
        excerpt: trim_excerpt(&content, 500),
    })
}

fn text_field(map: &serde_json::Map<String, Value>, key: &str) -> Result<String, String> {
    match map.get(key).and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        _ => Err(format!("z.ai field '{key}' must be a non-empty string")),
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

  #[test]
    fn zai_search_hits_parse_from_a_response() {
        let body = r#"{"search_result":[{"title":"Regal","link":"https://regal.example","content":"catalog"}]}"#;
        let hits = parse_search_hits(body).unwrap();
        assert_eq!(hits[0].url, "https://regal.example");
    }

    #[test]
    fn zai_reader_excerpt_is_trimmed() {
        let body = r#"{"reader_result":{"title":"T","url":"https://x.example","content":"hello world"}}"#;
        let read = parse_page_read(body, "https://x.example").unwrap();
        assert_eq!(read.excerpt, "hello world");
    }
}