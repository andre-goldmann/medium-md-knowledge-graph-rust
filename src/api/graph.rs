use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::state::ApiState;
use crate::export;
use crate::ideas::gate;
use crate::search;

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default = "default_limit")]
    pub limit: i64,
}

fn default_limit() -> i64 {
    10
}

pub async fn graph_status(State(state): State<Arc<ApiState>>) -> Result<Json<Value>, StatusCode> {
    let rebuilding = state
        .graph_rebuilding
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    let currency = gate::check_graph_currency(&state.settings).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let error = state
        .graph_rebuild_error
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    Ok(Json(json!({
        "current": currency.current && !rebuilding,
        "rebuilding": rebuilding,
        "reasons": currency.reasons,
        "error": error,
    })))
}

pub async fn related_report(
    State(state): State<Arc<ApiState>>,
    Path(path): Path<String>,
) -> Result<String, StatusCode> {
    let conn = open_db(state.as_ref())?;
    let top_n = usize::try_from(state.settings.export.related_top_n).unwrap_or(10);
    export::render_report(&conn, &path, top_n).map_err(|_| StatusCode::NOT_FOUND)
}

pub async fn search(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Value>, StatusCode> {
    let conn = open_db(state.as_ref())?;
    search::search_entry_point(&conn, &query.q, query.limit)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn open_db(state: &ApiState) -> Result<rusqlite::Connection, StatusCode> {
    let path = state.graph_read_path();
    if !path.exists() {
        return Err(StatusCode::NOT_FOUND);
    }
    crate::graph_store::connect(&path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::TokenPair;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn graph_state(root: &std::path::Path) -> Arc<ApiState> {
        let mut settings = crate::settings::Settings::default();
        settings.paths.library_home = Some(root.to_path_buf());
        settings.paths.root_article_scan = true;
        settings.paths.articles_dir = root.to_path_buf();
        settings.paths.database_path = root.join("data").join("knowledge.db");
        settings.ideas.output_dir = root.join("local-medium-out");
        std::fs::create_dir_all(root.join("data")).unwrap();
        Arc::new(ApiState::new(
            settings,
            TokenPair {
                phone: "phone".into(),
                upload: "upload".into(),
            },
        ))
    }

    #[tokio::test]
    async fn graph_status_reports_a_missing_graph() {
        let root = std::env::temp_dir().join(format!("api-graph-status-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("hello-aaaaaaaaaaaa.md"), "# Hello\n").unwrap();
        let app = crate::api::router(graph_state(&root));
        let resp = app
            .oneshot(
                Request::get("/graph/status")
                    .header("authorization", "Bearer phone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["current"], false);
        assert_eq!(body["rebuilding"], false);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn article_markdown_stays_readable_when_the_graph_is_missing() {
        let root = std::env::temp_dir().join(format!("api-graph-article-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("hello-aaaaaaaaaaaa.md"), "# Hello\n").unwrap();
        let app = crate::api::router(graph_state(&root));
        let related = app
            .clone()
            .oneshot(
                Request::get("/graph/related/hello-aaaaaaaaaaaa.md")
                    .header("authorization", "Bearer phone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(related.status(), StatusCode::NOT_FOUND);
        let article = app
            .oneshot(
                Request::get("/articles/hello-aaaaaaaaaaaa.md")
                    .header("authorization", "Bearer phone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(article.status(), StatusCode::OK);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn graph_status_reports_rebuilding() {
        let root = std::env::temp_dir().join(format!("api-graph-rebuild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = graph_state(&root);
        *state.graph_rebuilding.lock().unwrap() = true;
        let app = crate::api::router(state);
        let resp = app
            .oneshot(
                Request::get("/graph/status")
                    .header("authorization", "Bearer phone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["rebuilding"], true);
        assert_eq!(body["current"], false);
        let _ = std::fs::remove_dir_all(&root);
    }
}