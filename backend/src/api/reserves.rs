//! Public reserve reads and the coverage summary.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::db;
use crate::domain::models::ReserveSnapshot;
use crate::error::AppResult;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    pub limit: Option<i64>,
}

/// `GET /v1/custodians/:slug/reserves/latest`
pub async fn latest(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Option<ReserveSnapshot>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let snap = db::reserves::latest_snapshot(state.db(), custodian.id).await?;
    Ok(Json(snap))
}

/// `GET /v1/custodians/:slug/reserves/history`
pub async fn history(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> AppResult<Json<Vec<ReserveSnapshot>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let rows = db::reserves::snapshot_history(state.db(), custodian.id, limit).await?;
    Ok(Json(rows))
}

/// `GET /v1/custodians/:slug/coverage`
///
/// A single summary tying the latest attestation (the proven solvency result and
/// liability commitment) to the latest live reserve snapshot. The proof is the
/// authority for solvency; the reserve figure is the live backing.
pub async fn coverage(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let attestation = db::attestations::latest(state.db(), custodian.id).await?;
    let reserves = db::reserves::latest_snapshot(state.db(), custodian.id).await?;

    Ok(Json(json!({
        "custodian": custodian.slug,
        "paused": custodian.paused,
        "attestation": attestation,
        "reserves": reserves,
        "solvent": attestation.as_ref().map(|a| a.result),
    })))
}
