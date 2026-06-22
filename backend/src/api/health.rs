//! Liveness and readiness.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

/// Liveness: the process is up. Never touches the database.
pub async fn live() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// Readiness: the database is reachable. Returns 200 with `ready: true/false`.
pub async fn ready(State(state): State<AppState>) -> Json<Value> {
    let db_ok = sqlx::query("SELECT 1")
        .execute(state.db())
        .await
        .is_ok();
    Json(json!({
        "ready": db_ok,
        "database": db_ok,
        "network": state.config().stellar.network,
    }))
}
