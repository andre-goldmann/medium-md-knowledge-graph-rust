use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::articles::{list_article_entries, read_article_markdown};
use crate::api::state::ApiState;
use crate::export;
use crate::ideas::artifacts::report_path;
use crate::ideas::gate;
use crate::ideas::product_owner::artifacts;
use crate::ideas::product_owner::memory;
use crate::pipeline::sha256_file;

#[derive(Deserialize, Default)]
pub struct PullRequest {
    #[serde(default)]
    pub articles: BTreeMap<String, String>,
    #[serde(default)]
    pub idea_report_sha256: String,
    #[serde(default)]
    pub analyzed_sha256: String,
    #[serde(default)]
    pub graph_sha256: String,
}

#[derive(Serialize)]
pub struct PullResponse {
    pub graph: GraphPull,
    pub articles_changed: Vec<ArticlePull>,
    pub articles_removed: Vec<String>,
    pub idea_report: Option<String>,
    pub idea_report_sha256: String,
    pub analyzed: Option<Vec<AnalyzedPull>>,
    pub analyzed_sha256: String,
}

#[derive(Serialize)]
pub struct GraphPull {
    pub current: bool,
    pub rebuilding: bool,
    pub sha256: String,
    pub related_reports: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct ArticlePull {
    pub path: String,
    pub sha256: String,
    pub markdown: String,
}

#[derive(Serialize)]
pub struct AnalyzedPull {
    pub name: String,
    pub standing: String,
    pub project_description: String,
    pub backlog: String,
}

pub async fn pull(
    State(state): State<Arc<ApiState>>,
    Json(request): Json<PullRequest>,
) -> Result<Json<PullResponse>, StatusCode> {
    let entries = list_article_entries(state.as_ref())?;
    let mut articles_changed = Vec::new();
    let mut seen = BTreeMap::new();
    for entry in &entries {
        seen.insert(entry.path.clone(), entry.sha256.clone());
        if request.articles.get(&entry.path) != Some(&entry.sha256) {
            let markdown = read_article_markdown(state.as_ref(), &entry.path)?;
            articles_changed.push(ArticlePull {
                path: entry.path.clone(),
                sha256: entry.sha256.clone(),
                markdown,
            });
        }
    }
    let articles_removed = request
        .articles
        .keys()
        .filter(|path| !seen.contains_key(*path))
        .cloned()
        .collect();

    let rebuilding = state
        .graph_rebuilding
        .lock()
        .map(|flag| *flag)
        .unwrap_or(false);
    let currency = gate::check_graph_currency(&state.settings)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let graph_path = state.graph_read_path();
    let graph_sha256 = if graph_path.exists() {
        sha256_file(&graph_path).unwrap_or_default()
    } else {
        String::new()
    };
    let mut related_reports = BTreeMap::new();
    if graph_path.exists() && request.graph_sha256 != graph_sha256 {
        if let Ok(conn) = crate::graph_store::connect(&graph_path) {
            let top_n = usize::try_from(state.settings.export.related_top_n).unwrap_or(10);
            for entry in &entries {
                if let Ok(report) = export::render_report(&conn, &entry.path, top_n) {
                    related_reports.insert(entry.path.clone(), report);
                }
            }
        }
    }

    let report_file = report_path(&state.settings.ideas.output_dir);
    let idea_report_sha256 = if report_file.exists() {
        sha256_file(&report_file).unwrap_or_default()
    } else {
        String::new()
    };
    let idea_report = if idea_report_sha256 != request.idea_report_sha256 {
        fs::read_to_string(&report_file).ok()
    } else {
        None
    };

    let analyzed_sha256 = analyzed_bundle_hash(&state.settings.ideas.output_dir);
    let analyzed = if analyzed_sha256 != request.analyzed_sha256 {
        Some(load_analyzed_bundle(state.as_ref())?)
    } else {
        None
    };
    Ok(Json(PullResponse {
        graph: GraphPull {
            current: currency.current && !rebuilding,
            rebuilding,
            sha256: graph_sha256,
            related_reports,
        },
        articles_changed,
        articles_removed,
        idea_report,
        idea_report_sha256,
        analyzed,
        analyzed_sha256,
    }))
}

fn load_analyzed_bundle(state: &ApiState) -> Result<Vec<AnalyzedPull>, StatusCode> {
    let output_dir = &state.settings.ideas.output_dir;
    let ideas = memory::load(output_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::new();
    for idea in ideas {
        let dir = artifacts::pair_dir(output_dir, &idea.name);
        out.push(AnalyzedPull {
            name: idea.name,
            standing: idea.standing,
            project_description: fs::read_to_string(artifacts::description_path(&dir)).unwrap_or_default(),
            backlog: fs::read_to_string(artifacts::backlog_path(&dir)).unwrap_or_default(),
        });
    }
    Ok(out)
}

fn analyzed_bundle_hash(output_dir: &std::path::Path) -> String {
    let mut parts = Vec::new();
    if let Ok(ideas) = memory::load(output_dir) {
        for idea in ideas {
            let dir = artifacts::pair_dir(output_dir, &idea.name);
            parts.push(idea.name);
            parts.push(idea.standing);
            parts.push(fs::read_to_string(artifacts::description_path(&dir)).unwrap_or_default());
            parts.push(fs::read_to_string(artifacts::backlog_path(&dir)).unwrap_or_default());
        }
    }
    crate::pipeline::sha256_text_bytes(parts.join("\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::TokenPair;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state(root: &std::path::Path) -> Arc<ApiState> {
        let mut settings = crate::settings::Settings::default();
        settings.paths.library_home = Some(root.to_path_buf());
        settings.paths.root_article_scan = true;
        settings.paths.articles_dir = root.to_path_buf();
        settings.paths.database_path = root.join("data").join("knowledge.db");
        settings.ideas.output_dir = root.join("local-medium-out");
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(&settings.ideas.output_dir).unwrap();
        Arc::new(ApiState::new(
            settings,
            TokenPair {
                phone: "phone".into(),
                upload: "upload".into(),
            },
        ))
    }

    async fn json_body(response: axum::http::Response<Body>) -> serde_json::Value {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn pull_returns_full_copy_then_only_changes() {
        let root = std::env::temp_dir().join(format!("api-pull-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("hello-aaaaaaaaaaaa.md"), "# Hello\n\nBody").unwrap();
        let state = test_state(&root);
        fs::write(
            root.join("local-medium-out").join("idea-report.md"),
            "# Idea Report\nAgent: z.ai\n",
        )
        .unwrap();
        let app = crate::api::router(state);

        let first = app
            .clone()
            .oneshot(
                Request::post("/pull")
                    .header("authorization", "Bearer phone")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let first_json = json_body(first).await;
        assert_eq!(first_json["articles_changed"].as_array().unwrap().len(), 1);
        assert!(first_json["idea_report"]
            .as_str()
            .unwrap()
            .contains("Idea Report"));
        let sha = first_json["articles_changed"][0]["sha256"]
            .as_str()
            .unwrap()
            .to_string();
        let report_sha = first_json["idea_report_sha256"].as_str().unwrap().to_string();

        let second = app
            .oneshot(
                Request::post("/pull")
                    .header("authorization", "Bearer phone")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "articles": { "hello-aaaaaaaaaaaa.md": sha },
                            "idea_report_sha256": report_sha,
                            "analyzed_sha256": first_json["analyzed_sha256"],
                            "graph_sha256": first_json["graph"]["sha256"],
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::OK);
        let second_json = json_body(second).await;
        assert!(second_json["articles_changed"].as_array().unwrap().is_empty());
        assert!(second_json["idea_report"].is_null());

        let _ = fs::remove_dir_all(&root);
    }
}
