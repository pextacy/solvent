//! Public solvency SLA / trust-score read.
//!
//! Aggregates a custodian's mirrored attestation history into a verifiable track
//! record (solvency rate, streaks, freshness). The contract is the source of
//! truth; this only counts and ratios over real attestations, so a counterparty
//! gets a single, checkable trust signal without reading the whole history.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;

use crate::api::custodian_or_404;
use crate::db;
use crate::domain::sla::{self, SlaReport};
use crate::error::AppResult;
use crate::state::AppState;

/// Hard cap on how many attestations the SLA scans, so the aggregation stays
/// cheap even for a custodian with a long history.
const MAX_SCAN: i64 = 10_000;

#[derive(Debug, Deserialize)]
pub struct SlaQuery {
    /// Optionally bound the window to the most recent `limit` attestations.
    pub limit: Option<i64>,
}

/// `GET /v1/custodians/:slug/sla`
pub async fn report(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<SlaQuery>,
) -> AppResult<Json<SlaReport>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let limit = q.limit.unwrap_or(MAX_SCAN).clamp(1, MAX_SCAN);
    // Newest-first page; the computation sorts by on-chain id internally.
    let history = db::attestations::history(state.db(), custodian.id, limit, None).await?;
    let now = Utc::now().timestamp();
    Ok(Json(sla::compute(&history, now)))
}
