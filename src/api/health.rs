use axum::Json;
use serde_json::{json, Value};

pub async fn health_phone() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}