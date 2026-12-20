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
    Ok(Json(json!({
        "current": currency.current && !rebuilding,
        "rebuilding": rebuilding,
        "reasons": currency.reasons,
    })))
}

pub async fn related_report(
    State(state): State<Arc<ApiState>>,
    Path(path): Path<String>,
) -> Result<String, StatusCode> {
    if graph_reads_blocked(state.as_ref())? {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let currency = gate::check_graph_currency(&state.settings).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !currency.current {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let conn = open_db(state.as_ref())?;
    let top_n = usize::try_from(state.settings.export.related_top_n).unwrap_or(10);
    export::render_report(&conn, &path, top_n).map_err(|_| StatusCode::NOT_FOUND)
}

pub async fn search(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Value>, StatusCode> {
    if graph_reads_blocked(state.as_ref())? {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let currency = gate::check_graph_currency(&state.settings).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !currency.current {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let conn = open_db(state.as_ref())?;
    search::search_entry_point(&conn, &query.q, query.limit)
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn graph_reads_blocked(state: &ApiState) -> Result<bool, StatusCode> {
    Ok(state
        .graph_rebuilding
        .lock()
        .map(|g| *g)
        .unwrap_or(false))
}

fn open_db(state: &ApiState) -> Result<rusqlite::Connection, StatusCode> {
    let path = &state.settings.paths.database_path;
    if !path.exists() {
        return Err(StatusCode::NOT_FOUND);
    }
    crate::graph_store::connect(path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}