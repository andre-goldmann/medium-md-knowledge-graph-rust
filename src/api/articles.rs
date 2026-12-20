use std::fs;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::state::ApiState;
use crate::library_home::scan_article_paths;
use crate::markdowner;
use crate::pipeline::{rel_path, sha256_file};

#[derive(Serialize)]
pub struct ArticleEntry {
    pub path: String,
    pub sha256: String,
    pub medium_post_id: Option<String>,
}

pub fn list_article_entries(state: &ApiState) -> Result<Vec<ArticleEntry>, StatusCode> {
    let paths = state.settings.paths.clone();
    let root = state.articles_root().clone();
    let files = scan_article_paths(&paths).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut out = Vec::new();
    for path in files {
        let rel = rel_path(&root, &path);
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        out.push(ArticleEntry {
            path: rel,
            sha256: sha256_file(&path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            medium_post_id: markdowner::medium_post_id_from_filename(name),
        });
    }
    Ok(out)
}

pub fn read_article_markdown(state: &ApiState, path: &str) -> Result<String, StatusCode> {
    let safe = sanitize_article_path(path)?;
    let full = state.articles_root().join(&safe);
    if !full.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    fs::read_to_string(&full).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub async fn list_articles(State(state): State<Arc<ApiState>>) -> Result<Json<Vec<ArticleEntry>>, StatusCode> {
    Ok(Json(list_article_entries(state.as_ref())?))
}

pub async fn get_article(
    State(state): State<Arc<ApiState>>,
    Path(path): Path<String>,
) -> Result<String, StatusCode> {
    read_article_markdown(state.as_ref(), &path)
}

#[derive(Deserialize)]
pub struct UploadBody {
    pub path: String,
    pub markdown: String,
}

pub async fn upload_article(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<UploadBody>,
) -> Result<Json<Value>, StatusCode> {
    let safe = sanitize_article_path(&body.path)?;
    let name = std::path::Path::new(&safe)
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(StatusCode::BAD_REQUEST)?;
    let post_id = markdowner::medium_post_id_from_filename(name).ok_or(StatusCode::BAD_REQUEST)?;
    if existing_post_id(state.as_ref(), &post_id)? {
        return Err(StatusCode::CONFLICT);
    }
    let full = state.articles_root().join(&safe);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    fs::write(&full, &body.markdown).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    trigger_graph_rebuild(state);
    Ok(Json(json!({ "path": safe, "medium_post_id": post_id })))
}

fn existing_post_id(state: &ApiState, post_id: &str) -> Result<bool, StatusCode> {
    let paths = state.settings.paths.clone();
    let root = state.articles_root();
    let files = scan_article_paths(&paths).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if markdowner::medium_post_id_from_filename(name).as_deref() == Some(post_id) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn sanitize_article_path(path: &str) -> Result<String, StatusCode> {
    if path.is_empty() || path.contains("..") || path.starts_with('/') {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(path.replace('\\', "/"))
}

fn trigger_graph_rebuild(state: Arc<ApiState>) {
    state.snapshot_last_graph();
    if let Ok(mut flag) = state.graph_rebuilding.lock() {
        *flag = true;
    }
    std::thread::spawn(move || {
        let settings = state.settings.clone();
        if let Ok(mut encoder) = crate::embed::MiniLm::load(&settings.embeddings) {
            let _ = crate::pipeline::run_pipeline(&settings, false, &mut encoder);
        }
        if let Ok(mut flag) = state.graph_rebuilding.lock() {
            *flag = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::auth::TokenPair;
    use axum::body::Body;
    use axum::http::Request;
    use axum::Router;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[tokio::test]
    async fn upload_and_pull_articles() {
        let root = std::env::temp_dir().join(format!("api-articles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = Arc::new(ApiState::new(
            {
                let mut settings = crate::settings::Settings::default();
                settings.paths.library_home = Some(root.clone());
                settings.paths.root_article_scan = true;
                settings.paths.articles_dir = root.clone();
                settings
            },
            TokenPair {
                phone: "phone".into(),
                upload: "upload".into(),
            },
        ));
        let app = crate::api::router(state);

        let upload = app
            .clone()
            .oneshot(
                Request::post("/articles/upload")
                    .header("authorization", "Bearer upload")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "path": "hello-aaaaaaaaaaaa.md",
                            "markdown": "# Hello\n"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(upload.status(), StatusCode::OK);

        let dup = app
            .clone()
            .oneshot(
                Request::post("/articles/upload")
                    .header("authorization", "Bearer upload")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "path": "other-aaaaaaaaaaaa.md",
                            "markdown": "# Dup\n"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup.status(), StatusCode::CONFLICT);

        let list = app
            .clone()
            .oneshot(
                Request::get("/articles")
                    .header("authorization", "Bearer phone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::OK);
        let body = String::from_utf8(
            list.into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(body.contains("hello-aaaaaaaaaaaa.md"));

        let phone_upload = app
            .oneshot(
                Request::post("/articles/upload")
                    .header("authorization", "Bearer phone")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(phone_upload.status(), StatusCode::UNAUTHORIZED);

        let _ = std::fs::remove_dir_all(&root);
    }
}