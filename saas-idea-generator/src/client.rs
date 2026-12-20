use serde::Deserialize;
use serde_json::json;

use crate::state::{AnalyzedCopy, OfflineArticle, OfflineCopy, SyncState};

#[derive(Debug)]
pub struct PullSummary {
    pub finished_at: String,
    pub offline: OfflineCopy,
}

pub fn pull_all(sync: &SyncState) -> Result<PullSummary, String> {
    if sync.origin.trim().is_empty() || sync.token.trim().is_empty() {
        return Err("Set the HTTPS origin and phone token on Sync first.".into());
    }
    let client = agent();
    let origin = sync.origin.trim_end_matches('/');
    health(&client, origin, &sync.token)?;
    let body = json!({
        "articles": sync.offline.article_hashes,
        "idea_report_sha256": sync.offline.idea_report_sha256,
        "analyzed_sha256": sync.offline.analyzed_sha256,
        "graph_sha256": sync.offline.graph_sha256,
    });
    let response: PullResponse = post_json(
        &client,
        &format!("{origin}/pull"),
        &sync.token,
        &body,
    )?;
    let mut offline = sync.offline.clone();
    for removed in response.articles_removed {
        offline.articles.retain(|article| article.path != removed);
        offline.article_hashes.remove(&removed);
        offline.related_reports.remove(&removed);
    }
    for changed in response.articles_changed {
        let title = changed
            .markdown
            .lines()
            .find(|line| line.starts_with("# "))
            .map(|line| line.trim_start_matches("# ").to_string())
            .unwrap_or_else(|| changed.path.clone());
        offline.article_hashes.insert(changed.path.clone(), changed.sha256);
        if let Some(existing) = offline
            .articles
            .iter_mut()
            .find(|article| article.path == changed.path)
        {
            existing.title = title;
            existing.body = changed.markdown;
        } else {
            offline.articles.push(OfflineArticle {
                path: changed.path,
                title,
                body: changed.markdown,
            });
        }
    }
    if let Some(report) = response.idea_report {
        offline.idea_report = report;
    }
    offline.idea_report_sha256 = response.idea_report_sha256;
    if let Some(analyzed) = response.analyzed {
        offline.analyzed = analyzed
            .into_iter()
            .map(|item| AnalyzedCopy {
                name: item.name,
                standing: item.standing,
                project_description: item.project_description,
                backlog: item.backlog,
            })
            .collect();
    }
    offline.analyzed_sha256 = response.analyzed_sha256;
    if response.graph.sha256 != sync.offline.graph_sha256 {
        offline.related_reports = response.graph.related_reports;
    }
    offline.graph_sha256 = response.graph.sha256;
    offline.graph_rebuilding = response.graph.rebuilding;
    Ok(PullSummary {
        finished_at: chrono_like_now(),
        offline,
    })
}

pub fn start_ideas_run(sync: &SyncState, agent_name: &str, concept: &str, after: &str) -> Result<(), String> {
    if concept.trim().is_empty() && after.trim().is_empty() {
        return Err("An Ideas run needs a Concept or an --after day.".into());
    }
    refuse_offline_job(sync)?;
    let mut concepts = Vec::new();
    if !concept.trim().is_empty() {
        concepts.push(concept.trim().to_string());
    }
    post_json::<serde_json::Value>(
        &agent(),
        &format!("{}/ideas/run", sync.origin.trim_end_matches('/')),
        &sync.token,
        &json!({ "agent": agent_name, "concepts": concepts, "after": after }),
    )?;
    Ok(())
}

pub fn start_product_owner(
    sync: &SyncState,
    agent_name: &str,
    idea: &str,
    owner: &str,
) -> Result<(), String> {
    refuse_offline_job(sync)?;
    post_json::<serde_json::Value>(
        &agent(),
        &format!("{}/product-owner/run", sync.origin.trim_end_matches('/')),
        &sync.token,
        &json!({ "agent": agent_name, "idea": idea, "owner": owner }),
    )?;
    Ok(())
}

pub fn edit_standing(sync: &SyncState, name: &str, standing: &str) -> Result<(), String> {
    refuse_offline_job(sync)?;
    let origin = sync.origin.trim_end_matches('/');
    let encoded = urlencoding_lite(name);
    put_json(
        &agent(),
        &format!("{origin}/analyzed/{encoded}/standing"),
        &sync.token,
        &json!({ "standing": standing }),
    )
}

fn refuse_offline_job(sync: &SyncState) -> Result<(), String> {
    if sync.origin.trim().is_empty() || sync.token.trim().is_empty() {
        return Err("The backend is unreachable: set origin and token on Sync.".into());
    }
    health(&agent(), sync.origin.trim_end_matches('/'), &sync.token)
}

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .build(),
    )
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

fn post_json<T: for<'de> Deserialize<'de>>(
    client: &ureq::Agent,
    url: &str,
    token: &str,
    body: &serde_json::Value,
) -> Result<T, String> {
    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .send_json(body)
        .map_err(|err| format!("POST {url}: {err}"))?;
    read_json(response, url)
}

fn put_json(
    client: &ureq::Agent,
    url: &str,
    token: &str,
    body: &serde_json::Value,
) -> Result<(), String> {
    let response = client
        .put(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .send_json(body)
        .map_err(|err| format!("PUT {url}: {err}"))?;
    if response.status().as_u16() == 401 {
        return Err("wrong phone token (401)".into());
    }
    if !response.status().is_success() {
        return Err(format!("PUT {url} failed: {}", response.status()));
    }
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(
    response: ureq::http::Response<ureq::Body>,
    url: &str,
) -> Result<T, String> {
    if response.status().as_u16() == 401 {
        return Err("wrong phone token (401)".into());
    }
    if !response.status().is_success() {
        return Err(format!("{url} failed: {}", response.status()));
    }
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}

fn urlencoding_lite(value: &str) -> String {
    value.replace(' ', "%20")
}

#[derive(Deserialize)]
struct PullResponse {
    graph: GraphPull,
    articles_changed: Vec<ArticlePull>,
    articles_removed: Vec<String>,
    idea_report: Option<String>,
    idea_report_sha256: String,
    analyzed: Option<Vec<AnalyzedPull>>,
    analyzed_sha256: String,
}

#[derive(Deserialize)]
struct GraphPull {
    rebuilding: bool,
    sha256: String,
    related_reports: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct ArticlePull {
    path: String,
    sha256: String,
    markdown: String,
}

#[derive(Deserialize)]
struct AnalyzedPull {
    name: String,
    standing: String,
    project_description: String,
    backlog: String,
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

    #[test]
    fn ideas_run_refuses_without_concept_or_after() {
        let mut sync = SyncState::default();
        sync.origin = "https://example.test".into();
        sync.token = "phone".into();
        let err = start_ideas_run(&sync, "zai", "", "").unwrap_err();
        assert!(err.contains("Concept") || err.contains("--after"));
    }
}
