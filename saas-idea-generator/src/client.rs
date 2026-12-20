use serde::Deserialize;

use crate::state::{OfflineArticle, OfflineCopy, SyncState};

#[derive(Debug)]
pub struct PullSummary {
    pub finished_at: String,
    pub offline: OfflineCopy,
}

pub fn pull_all(sync: &SyncState) -> Result<PullSummary, String> {
    if sync.origin.trim().is_empty() || sync.token.trim().is_empty() {
        return Err("Set the HTTPS origin and phone token on Sync first.".into());
    }
    let client = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .build(),
    );
    let origin = sync.origin.trim_end_matches('/');
    health(&client, origin, &sync.token)?;
    let entries: Vec<ArticleEntry> = get_json(
        &client,
        &format!("{origin}/articles"),
        &sync.token,
    )?;
    let mut articles = Vec::new();
    for entry in entries {
        let response = client
            .get(&format!("{origin}/articles/{}", entry.path))
            .header("Authorization", format!("Bearer {}", sync.token))
            .call()
            .map_err(|err| format!("article '{}': {err}", entry.path))?;
        let body = response
            .into_body()
            .read_to_string()
            .map_err(|err| err.to_string())?;
        let title = body
            .lines()
            .find(|line| line.starts_with("# "))
            .map(|line| line.trim_start_matches("# ").to_string())
            .unwrap_or_else(|| entry.path.clone());
        articles.push(OfflineArticle {
            path: entry.path,
            title,
            body,
        });
    }
    let status: GraphStatus = get_json(
        &client,
        &format!("{origin}/graph/status"),
        &sync.token,
    )?;
    let idea_report = fetch_text_file(&sync.offline.idea_report);
    let analyzed_json = sync.offline.analyzed_json.clone();
    Ok(PullSummary {
        finished_at: chrono_like_now(),
        offline: OfflineCopy {
            articles,
            idea_report,
            analyzed_json,
            graph_rebuilding: status.rebuilding,
        },
    })
}

fn fetch_text_file(existing: &str) -> String {
    if existing.is_empty() {
        "(Idea report will arrive after a pull that bundles idea artifacts.)".into()
    } else {
        existing.to_string()
    }
}

fn health(client: &ureq::Agent, origin: &str, token: &str) -> Result<(), String> {
    let response = client
        .get(&format!("{origin}/health"))
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|err| format!("backend unreachable: {err}"))?;
    if response.status().as_u16() == 401 {
        return Err("wrong phone token (401)".into());
    }
    if !response.status().is_success() {
        return Err(format!("health check failed: {}", response.status()));
    }
    Ok(())
}

fn get_json<T: for<'de> Deserialize<'de>>(
    client: &ureq::Agent,
    url: &str,
    token: &str,
) -> Result<T, String> {
    let response = client
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|err| format!("GET {url}: {err}"))?;
 	let text = response
        .into_body()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}

#[derive(Deserialize)]
struct ArticleEntry {
    path: String,
}

#[derive(Deserialize)]
struct GraphStatus {
    rebuilding: bool,
}

fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix-{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_refuses_missing_credentials() {
        let sync = SyncState::default();
        assert!(pull_all(&sync).is_err());
    }
}