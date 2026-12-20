use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::state::ApiState;
use crate::ideas::product_owner::memory::{self, AnalyzedIdea};

#[derive(Deserialize)]
pub struct StandingBody {
    pub standing: String,
}

pub async fn put_standing(
    State(state): State<Arc<ApiState>>,
    Path(name): Path<String>,
    Json(body): Json<StandingBody>,
) -> Result<Json<Value>, StatusCode> {
    let output_dir = &state.settings.ideas.output_dir;
    std::fs::create_dir_all(output_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut ideas = memory::load(output_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(index) = ideas.iter().position(|idea| idea.name == name) else {
        return Err(StatusCode::NOT_FOUND);
    };
    ideas[index].standing = body.standing.clone();
    let standing = ideas[index].standing.clone();
    memory::store(output_dir, &ideas).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "name": name, "standing": standing })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::TokenPair;

    #[tokio::test]
    async fn standing_edit_round_trip() {
        let root = std::env::temp_dir().join(format!("api-standing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root.join("out")).unwrap();
        memory::store(
            &root.join("out"),
            &[AnalyzedIdea {
                name: "Shelf".into(),
                standing: "old".into(),
                artifact_dir: Some("shelf".into()),
            }],
        )
        .unwrap();
        let state = Arc::new(ApiState::new(
            {
                let mut s = crate::settings::Settings::default();
                s.ideas.output_dir = root.join("out");
                s
            },
            TokenPair {
                phone: "phone".into(),
                upload: "upload".into(),
            },
        ));
        let app = crate::api::router(state);
        use axum::body::Body;
        use axum::http::Request;
        use http_body_util::BodyExt;
        use tower::ServiceExt;

        let resp = app
            .oneshot(
                Request::put("/analyzed/Shelf/standing")
                    .header("authorization", "Bearer phone")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"standing":"corrected"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let stored = memory::load(&root.join("out")).unwrap();
        assert_eq!(stored[0].standing, "corrected");
        let _ = std::fs::remove_dir_all(&root);
    }
}