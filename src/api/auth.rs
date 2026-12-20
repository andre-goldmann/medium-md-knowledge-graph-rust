use std::sync::Arc;

use axum::extract::State;
use axum::http::{header::AUTHORIZATION, Request, StatusCode};
use axum::middleware::Next;
use axum::response::Response;

use super::state::ApiState;

#[derive(Clone)]
pub struct TokenPair {
    pub phone: String,
    pub upload: String,
}

pub fn load_tokens_from_env() -> Result<TokenPair, String> {
    let phone = std::env::var("KNOWLEDGE_PHONE_TOKEN")
        .map_err(|_| "KNOWLEDGE_PHONE_TOKEN is not set".to_string())?;
    let upload = std::env::var("KNOWLEDGE_UPLOAD_TOKEN")
        .map_err(|_| "KNOWLEDGE_UPLOAD_TOKEN is not set".to_string())?;
    if phone.is_empty() || upload.is_empty() {
        return Err("phone and upload tokens must be non-empty".to_string());
    }
    if phone == upload {
        return Err("phone and upload tokens must differ".to_string());
    }
    Ok(TokenPair { phone, upload })
}

fn bearer_token(headers: &axum::http::HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    Some(token.trim())
}

fn tokens_equal(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

pub async fn require_phone_token(
    State(state): State<Arc<ApiState>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    match bearer_token(request.headers()) {
        Some(token) if tokens_equal(token, &state.tokens.phone) => Ok(next.run(request).await),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

pub async fn require_upload_token(
    State(state): State<Arc<ApiState>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    match bearer_token(request.headers()) {
        Some(token) if tokens_equal(token, &state.tokens.upload) => Ok(next.run(request).await),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;

    #[test]
    fn bearer_scheme_is_case_insensitive() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, "bearer phone".parse().unwrap());
        assert_eq!(bearer_token(&headers), Some("phone"));
    }

    #[test]
    fn token_compare_rejects_a_different_value() {
        assert!(tokens_equal("phone", "phone"));
        assert!(!tokens_equal("phone", "upload"));
    }
}
