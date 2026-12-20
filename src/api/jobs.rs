use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::state::ApiState;
use crate::ideas;
use crate::ideas::gate;
use crate::ideas::product_owner::{self, PassRequest};
use crate::ideas::LiveClient;
use crate::ideas::ModelClient;

type JobError = (StatusCode, Json<Value>);

fn job_error(status: StatusCode, message: impl Into<String>) -> JobError {
    (status, Json(json!({ "error": message.into() })))
}

#[derive(Deserialize)]
pub struct IdeasRunBody {
    pub agent: String,
    #[serde(default)]
    pub concepts: Vec<String>,
    #[serde(default)]
    pub after: String,
}

pub async fn ideas_run(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<IdeasRunBody>,
) -> Result<Json<Value>, JobError> {
    if body.concepts.is_empty() && body.after.trim().is_empty() {
        return Err(job_error(
            StatusCode::BAD_REQUEST,
            "an ideas run needs a Concept or an after day",
        ));
    }
    let currency = gate::check_graph_currency(&state.settings)
        .map_err(|err| job_error(StatusCode::INTERNAL_SERVER_ERROR, err))?;
    if !currency.current {
        return Err(job_error(
            StatusCode::CONFLICT,
            gate::format_currency_error(&currency),
        ));
    }
    let settings = state.settings.clone();
    let mut owned = take_ideas_client(state.as_ref());
    let agent = body.agent.clone();
    let concepts = body.concepts.clone();
    let after = body.after.clone();
    let result = tokio::task::spawn_blocking(move || {
        let outcome = ideas::run_ideas(
            &settings,
            &ideas::IdeasRequest {
                agent: &agent,
                force: false,
                concepts: &concepts,
                after: &after,
            },
            owned.as_mut(),
        );
        (outcome, owned)
    })
    .await
    .map_err(|err| job_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    restore_ideas_client(state.as_ref(), result.1);
    result
        .0
        .map_err(|err| job_error(StatusCode::UNPROCESSABLE_ENTITY, err))?;
    Ok(Json(json!({ "status": "finished" })))
}

#[derive(Deserialize)]
pub struct ProductOwnerRunBody {
    pub agent: String,
    pub idea: String,
    #[serde(default)]
    pub owner: String,
}

pub async fn product_owner_run(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<ProductOwnerRunBody>,
) -> Result<Json<Value>, JobError> {
    let settings = state.settings.clone();
    let mut client = take_ideas_client(state.as_ref());
    let mut live_look = take_live_look(state.as_ref());
    let agent = body.agent.clone();
    let idea = body.idea.clone();
    let owner = body.owner.clone();
    let result = tokio::task::spawn_blocking(move || {
        let outcome = product_owner::run_pass(
            &settings,
            &PassRequest {
                agent: &agent,
                idea: &idea,
                owner: &owner,
            },
            client.as_mut(),
            live_look.as_mut(),
        );
        (outcome, client, live_look)
    })
    .await
    .map_err(|err| job_error(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;
    restore_ideas_client(state.as_ref(), result.1);
    restore_live_look(state.as_ref(), result.2);
    result
        .0
        .map_err(|err| job_error(StatusCode::UNPROCESSABLE_ENTITY, err))?;
    Ok(Json(json!({ "status": "finished" })))
}

fn take_ideas_client(state: &ApiState) -> Box<dyn ModelClient> {
    state
        .ideas_client
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_else(|| Box::new(LiveClient::from_settings(&state.settings)))
}

fn restore_ideas_client(state: &ApiState, client: Box<dyn ModelClient>) {
    if let Ok(mut slot) = state.ideas_client.lock() {
        if slot.is_none() {
            *slot = Some(client);
        }
    }
}

fn take_live_look(state: &ApiState) -> Box<dyn product_owner::LiveLook> {
    state
        .live_look
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_else(|| Box::new(product_owner::CliLiveLook::from_settings(&state.settings)))
}

fn restore_live_look(state: &ApiState, live_look: Box<dyn product_owner::LiveLook>) {
    if let Ok(mut slot) = state.live_look.lock() {
        if slot.is_none() {
            *slot = Some(live_look);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    struct FailingClient;

    impl ModelClient for FailingClient {
        fn complete(&mut self, _agent: &str, _system: &str, _user: &str) -> Result<String, String> {
            Err("agent refused".into())
        }
    }

    fn job_state(root: &std::path::Path) -> Arc<ApiState> {
        let mut settings = crate::settings::Settings::default();
        settings.paths.library_home = Some(root.to_path_buf());
        settings.paths.root_article_scan = true;
        settings.paths.articles_dir = root.to_path_buf();
        settings.paths.database_path = root.join("data").join("knowledge.db");
        settings.ideas.output_dir = root.join("local-medium-out");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(&settings.ideas.output_dir).unwrap();
        Arc::new(ApiState::new(
            settings,
            crate::api::TokenPair {
                phone: "p".into(),
                upload: "u".into(),
            },
        ))
    }

    fn write_empty_current_graph(root: &std::path::Path) {
        crate::graph_store::connect(&root.join("data").join("knowledge.db")).unwrap();
    }

    async fn json_body(response: axum::http::Response<Body>) -> Value {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn ideas_run_refuses_without_concept_or_after() {
        let root = std::env::temp_dir().join(format!("api-jobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = job_state(&root);
        let app = crate::api::router(state);
        let err = app
            .oneshot(
                Request::post("/ideas/run")
                    .header("authorization", "Bearer p")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agent":"zai"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(err.status(), StatusCode::BAD_REQUEST);
        let body = json_body(err).await;
        assert!(body["error"].as_str().unwrap().contains("Concept"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn ideas_run_refuses_a_stale_graph() {
        let root = std::env::temp_dir().join(format!("api-jobs-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = job_state(&root);
        let app = crate::api::router(state);
        let err = app
            .oneshot(
                Request::post("/ideas/run")
                    .header("authorization", "Bearer p")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agent":"zai","concepts":["kafka"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(err.status(), StatusCode::CONFLICT);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn ideas_run_succeeds_on_a_current_empty_graph() {
        let root = std::env::temp_dir().join(format!("api-jobs-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        write_empty_current_graph(&root);
        let state = job_state(&root);
        let app = crate::api::router(state);
        let ok = app
            .oneshot(
                Request::post("/ideas/run")
                    .header("authorization", "Bearer p")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agent":"zai","concepts":["kafka"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        assert!(root.join("local-medium-out").join("idea-report.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn upload_token_cannot_start_an_ideas_run() {
        let root = std::env::temp_dir().join(format!("api-jobs-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = job_state(&root);
        let app = crate::api::router(state);
        let err = app
            .oneshot(
                Request::post("/ideas/run")
                    .header("authorization", "Bearer u")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agent":"zai","concepts":["kafka"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(err.status(), StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_failed_ideas_run_returns_the_error_and_writes_no_report() {
        let root = std::env::temp_dir().join(format!("api-jobs-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let article = "# Hello\n\nBody\n";
        std::fs::write(root.join("hello-aaaaaaaaaaaa.md"), article).unwrap();
        let hash = crate::pipeline::sha256_file(&root.join("hello-aaaaaaaaaaaa.md")).unwrap();
        let db = root.join("data").join("knowledge.db");
        let conn = crate::graph_store::connect(&db).unwrap();
        conn.execute(
            "INSERT INTO articles (path, title, content_hash, published_at, created_at, updated_at)
             VALUES (?1, 'Hello', ?2, '2026-12-13', '2026-12-13T00:00:00Z', '2026-12-13T00:00:00Z')",
            rusqlite::params!["hello-aaaaaaaaaaaa.md", hash],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO processing_state
             (path, content_hash, stages_completed, schema_version, model_version, processing_version, updated_at)
             VALUES (?1, ?2, '[\"1\",\"2\",\"3\",\"4\",\"5\",\"6\",\"7\"]', '2', 'test', 'v4', '2026-12-13T00:00:00Z')",
            rusqlite::params!["hello-aaaaaaaaaaaa.md", hash],
        )
        .unwrap();
        drop(conn);
        let state = job_state(&root);
        if let Ok(mut slot) = state.ideas_client.lock() {
            *slot = Some(Box::new(FailingClient));
        }
        let app = crate::api::router(state);
        let err = app
            .oneshot(
                Request::post("/ideas/run")
                    .header("authorization", "Bearer p")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agent":"zai","after":"01.01.2026"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = json_body(err).await;
        assert!(body["error"].as_str().is_some(), "{body}");
        assert!(!root.join("local-medium-out").join("idea-report.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
