//! Coverage monitoring & alerts (read surface).
//!
//! Surfaces the derived monitoring signals computed by [`crate::domain::alerts`]
//! — the same computation the webhook dispatcher pushes from, so a polled status
//! and a pushed status never disagree. Every alert is computed from real
//! on-chain-mirrored state; none are synthetic. The endpoint is DB-only, cheap to
//! poll.

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::db;
use crate::domain::alerts;
use crate::error::AppResult;
use crate::state::AppState;

/// `GET /v1/custodians/:slug/alerts`
pub async fn list(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let attestation = db::attestations::latest(state.db(), custodian.id).await?;
    // Latest two snapshots, to detect a drop in backing.
    let snaps = db::reserves::snapshot_history(state.db(), custodian.id, 2).await?;
    let now = Utc::now().timestamp();

    let report = alerts::compute(attestation.as_ref(), &snaps, now);

    Ok(Json(json!({
        "status": report.status,
        "checkedAtUnix": now,
        "attestationAgeSeconds": report.attestation_age_seconds,
        "alerts": report.alerts,
    })))
}
