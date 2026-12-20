//! Headless HTTP API for the phone and admitting-PC upload.

pub mod auth;
pub(crate) mod articles;
mod graph;
mod health;
mod jobs;
mod pull;
mod standing;
mod state;

pub use auth::TokenPair;
pub use state::ApiState;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::routing::{get, post, put};
use axum::Router;

pub fn router(state: Arc<ApiState>) -> Router {
    let phone = Router::new()
        .route("/health", get(health::health_phone))
        .route("/pull", post(pull::pull))
        .route("/articles", get(articles::list_articles))
        .route("/articles/{path}", get(articles::get_article))
        .route("/graph/related/{path}", get(graph::related_report))
        .route("/graph/search", get(graph::search))
        .route("/graph/status", get(graph::graph_status))
        .route("/ideas/run", post(jobs::ideas_run))
        .route("/product-owner/run", post(jobs::product_owner_run))
        .route("/analyzed/{name}/standing", put(standing::put_standing))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_phone_token,
        ));

    let upload = Router::new()
        .route("/articles/upload", post(articles::upload_article))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_upload_token,
        ));

    Router::new()
        .merge(phone)
        .merge(upload)
        .with_state(state)
}

pub async fn serve(bind: SocketAddr, state: Arc<ApiState>) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|err| format!("failed to bind {bind}: {err}"))?;
    axum::serve(listener, router(state))
        .await
        .map_err(|err| format!("server error: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::settings::Settings;

    fn test_state(dir: &std::path::Path) -> Arc<ApiState> {
        let mut settings = Settings::default();
        settings.paths.library_home = Some(dir.to_path_buf());
        settings.paths.root_article_scan = true;
        settings.paths.articles_dir = dir.to_path_buf();
        settings.paths.database_path = dir.join("data").join("knowledge.db");
        settings.ideas.output_dir = dir.join("local-medium-out");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        Arc::new(ApiState::new(
            settings,
            TokenPair {
                phone: "phone-secret".into(),
                upload: "upload-secret".into(),
            },
        ))
    }

    async fn body_string(body: Body) -> String {
        String::from_utf8(
            body.collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn health_requires_token() {
        let root = std::env::temp_dir().join(format!("api-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = test_state(&root);
        let app = router(state);

        let no_token = app
            .clone()
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(no_token.status(), StatusCode::UNAUTHORIZED);

        let bad = app
            .clone()
            .oneshot(
                Request::get("/health")
                    .header("authorization", "Bearer wrong")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

        let ok = app
            .oneshot(
                Request::get("/health")
                    .header("authorization", "Bearer phone-secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn upload_token_cannot_read_health() {
        let root = std::env::temp_dir().join(format!("api-upload-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = test_state(&root);
        let app = router(state);

        let resp = app
            .oneshot(
                Request::get("/health")
                    .header("authorization", "Bearer upload-secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_dir_all(&root);
    }
}