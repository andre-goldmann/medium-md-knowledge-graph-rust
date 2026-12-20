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
) -> Result<Json<Value>, StatusCode> {
    if body.concepts.is_empty() && body.after.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let currency = gate::check_graph_currency(&state.settings).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !currency.current {
        return Err(StatusCode::CONFLICT);
    }
    let mut client = ideas::LiveClient::from_settings(&state.settings);
    ideas::run_ideas(
        &state.settings,
        &ideas::IdeasRequest {
            agent: &body.agent,
            force: false,
            concepts: &body.concepts,
            after: &body.after,
        },
        &mut client,
    )
    .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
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
) -> Result<Json<Value>, StatusCode> {
    let mut client = ideas::LiveClient::from_settings(&state.settings);
    let mut live_look = product_owner::CliLiveLook::from_settings(&state.settings);
    product_owner::run_pass(
        &state.settings,
        &PassRequest {
            agent: &body.agent,
            idea: &body.idea,
            owner: &body.owner,
        },
        &mut client,
        &mut live_look,
    )
    .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok(Json(json!({ "status": "finished" })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ideas_run_refuses_without_concept_or_after() {
        let root = std::env::temp_dir().join(format!("api-jobs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(ApiState::new(
            {
                let mut s = crate::settings::Settings::default();
                s.paths.library_home = Some(root.clone());
                s.paths.articles_dir = root.clone();
                s.ideas.output_dir = root.join("out");
                s
            },
            crate::api::TokenPair {
                phone: "p".into(),
                upload: "u".into(),
            },
        ));
        let err = ideas_run(
            State(state),
            Json(IdeasRunBody {
                agent: "zai".into(),
                concepts: vec![],
                after: String::new(),
            }),
        )
        .await;
        assert!(err.is_err());
        assert_eq!(err.unwrap_err(), StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(&root);
    }
}