//! Liveness and readiness.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

/// Liveness: the process is up. Never touches the database.
pub async fn live() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// Readiness: the database is reachable. Returns **200** when ready and **503**
/// when the database is unreachable, so an orchestrator/load-balancer readiness
/// probe (which checks the status code, not the body) correctly takes a
/// db-less instance out of rotation. The body carries the detail either way.
pub async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let db_ok = sqlx::query("SELECT 1").execute(state.db()).await.is_ok();
    let code = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        code,
        Json(json!({
            "ready": db_ok,
            "database": db_ok,
            "network": state.config().stellar.network,
        })),
    )
}
