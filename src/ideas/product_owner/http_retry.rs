//! HTTP calls for the live look: timeout, one retry on rate limit or
//! temporary unavailability.

use std::thread;
use std::time::Duration;

use ureq::Agent;

pub const WEB_TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_WAIT: Duration = Duration::from_millis(500);

pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(WEB_TIMEOUT))
        .build()
        .new_agent()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    MissingKey,
    RateLimited,
    QuotaExhausted,
    Unauthorized,
    Unavailable(String),
    Failed(String),
}

impl HttpError {
    pub fn into_message(self) -> String {
        match self {
            HttpError::MissingKey => "the API key is missing".to_string(),
            HttpError::RateLimited => "rate limit".to_string(),
            HttpError::QuotaExhausted => "quota or credits exhausted".to_string(),
            HttpError::Unauthorized => "unauthorized API key".to_string(),
            HttpError::Unavailable(reason) => reason,
            HttpError::Failed(reason) => reason,
        }
    }
}

pub fn with_retry<T>(mut run: impl FnMut() -> Result<T, HttpError>) -> Result<T, String> {
    match run() {
        Ok(value) => Ok(value),
        Err(HttpError::MissingKey) => Err(HttpError::MissingKey.into_message()),
        Err(HttpError::QuotaExhausted) => Err(HttpError::QuotaExhausted.into_message()),
        Err(HttpError::Unauthorized) => Err(HttpError::Unauthorized.into_message()),
        Err(HttpError::RateLimited | HttpError::Unavailable(_)) => {
            thread::sleep(RETRY_WAIT);
            match run() {
                Ok(value) => Ok(value),
                Err(retry) => Err(retry.into_message()),
            }
        }
        Err(HttpError::Failed(reason)) => Err(trimmed_error(&reason)),
    }
}

/// Default classifier for z.ai and other indexes without bespoke rules.
pub fn classify_status(status: u16, body: &str) -> HttpError {
    if status == 401 || status == 403 {
        return HttpError::Unauthorized;
    }
    if status == 402 {
        return HttpError::QuotaExhausted;
    }
    if status == 429 {
        return HttpError::RateLimited;
    }
    if (500..600).contains(&status) {
        return HttpError::Unavailable(format!("temporary unavailability (HTTP {status})"));
    }
    if body.contains("\"code\":\"1302\"") || body.contains("\"code\":1302") {
        return HttpError::RateLimited;
    }
    if body.contains("\"code\":\"1308\"") || body.contains("\"code\":1308") {
        return HttpError::RateLimited;
    }
    HttpError::Failed(format!("HTTP {status}: {}", trimmed_error(body)))
}

fn trimmed_error(text: &str) -> String {
    const LIMIT: usize = 500;
    if text.chars().count() <= LIMIT {
        text.to_string()
    } else {
        text.chars().take(LIMIT).collect()
    }
}

pub fn classify_brave_status(status: u16, body: &str) -> HttpError {
    if status == 402 {
        return HttpError::QuotaExhausted;
    }
    if status == 429 {
        if body.contains("QUOTA_LIMITED") {
            return HttpError::QuotaExhausted;
        }
        return HttpError::RateLimited;
    }
    if status == 401 || status == 403 {
        return HttpError::Unauthorized;
    }
    if (500..600).contains(&status) {
        return HttpError::Unavailable(format!("temporary unavailability (HTTP {status})"));
    }
    HttpError::Failed(format!("HTTP {status}: {}", trimmed_error(body)))
}

pub fn classify_exa_status(status: u16, body: &str) -> HttpError {
    if status == 402 {
        return HttpError::QuotaExhausted;
    }
    classify_status(status, body)
}

pub fn classify_tavily_status(status: u16, body: &str) -> HttpError {
    if status == 432 || status == 433 {
        return HttpError::QuotaExhausted;
    }
    classify_status(status, body)
}

pub fn classify_firecrawl_status(status: u16, body: &str) -> HttpError {
    if status == 402 {
        return HttpError::QuotaExhausted;
    }
    classify_status(status, body)
}

pub fn map_search_error(err: HttpError) -> String {
    err.into_message()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_runs_once_on_rate_limit() {
        let mut calls = 0;
        let result = with_retry(|| {
            calls += 1;
            if calls == 1 {
                Err(HttpError::RateLimited)
            } else {
                Ok("ok")
            }
        });
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 2);
    }

    #[test]
    fn retry_runs_once_on_temporary_unavailability() {
        let mut calls = 0;
        let result = with_retry(|| {
            calls += 1;
            if calls == 1 {
                Err(HttpError::Unavailable("timeout".into()))
            } else {
                Ok("ok")
            }
        });
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(calls, 2);
    }

    #[test]
    fn quota_exhausted_is_not_retried() {
        let mut calls = 0;
        let result: Result<(), String> = with_retry(|| {
            calls += 1;
            Err(HttpError::QuotaExhausted)
        });
        assert!(result.unwrap_err().contains("quota"));
        assert_eq!(calls, 1);
    }

    #[test]
    fn brave_quota_limited_is_quota_not_burst() {
        let body = r#"{"error":{"code":"QUOTA_LIMITED"}}"#;
        assert_eq!(classify_brave_status(429, body), HttpError::QuotaExhausted);
        let burst = r#"{"error":{"code":"RATE_LIMITED"}}"#;
        assert_eq!(classify_brave_status(429, burst), HttpError::RateLimited);
    }
}