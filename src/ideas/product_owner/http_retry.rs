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

#[derive(Debug)]
pub enum HttpError {
    MissingKey,
    RateLimited,
    Unavailable(String),
    Failed(String),
}

impl HttpError {
    pub fn into_message(self) -> String {
        match self {
            HttpError::MissingKey => "the API key is missing".to_string(),
            HttpError::RateLimited => "rate limit".to_string(),
            HttpError::Unavailable(reason) => reason,
            HttpError::Failed(reason) => reason,
        }
    }
}

pub fn with_retry<T>(mut run: impl FnMut() -> Result<T, HttpError>) -> Result<T, String> {
    match run() {
        Ok(value) => Ok(value),
        Err(HttpError::MissingKey) => Err(HttpError::MissingKey.into_message()),
        Err(HttpError::RateLimited | HttpError::Unavailable(_)) => {
            thread::sleep(RETRY_WAIT);
            match run() {
                Ok(value) => Ok(value),
                Err(retry) => Err(retry.into_message()),
            }
        }
        Err(HttpError::Failed(reason)) => Err(reason),
    }
}

pub fn classify_status(status: u16, body: &str) -> HttpError {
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
    HttpError::Failed(format!("HTTP {status}: {body}"))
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
}