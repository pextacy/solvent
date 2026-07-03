//! Public attestation reads. Served from the on-chain mirror the indexer keeps
//! current; `latest` falls back to a live contract read (and mirrors it) when the
//! mirror is empty, so the endpoint is correct even before the first indexer pass.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::db;
use crate::domain::models::Attestation;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    /// Page size (1..=100, default 25).
    pub limit: Option<i64>,
    /// Cursor: return attestations with onchain_id strictly less than this.
    pub before: Option<i64>,
}

/// `GET /v1/custodians/:slug/attestations/latest`
pub async fn latest(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Option<Attestation>>> {
    let custodian = custodian_or_404(&state, &slug).await?;

    if let Some(att) = db::attestations::latest(state.db(), custodian.id).await? {
        return Ok(Json(Some(att)));
    }

    // Mirror is empty — do a live read and persist it, then return the mirrored row.
    let source = custodian
        .stellar_source
        .clone()
        .or_else(|| custodian.prover_account.clone())
        .ok_or_else(|| AppError::Conflict("custodian has no stellar source configured".into()))?;
    let onchain = state
        .stellar()
        .latest_attestation(&source, &custodian.contract_id)
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;

    let Some(att) = onchain else {
        return Ok(Json(None));
    };

    // Derive the on-chain index from count - 1. If that read fails we must NOT
    // fabricate an id: defaulting to 0 would upsert the *latest* attestation under
    // id 0, and the `ON CONFLICT (custodian_id, onchain_id) DO NOTHING` would then
    // pin wrong data for the real attestation 0. Surface the failure instead of
    // mirroring a wrong row; the indexer will mirror it correctly later.
    let count = state
        .stellar()
        .attestation_count(&source, &custodian.contract_id)
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    let onchain_id = (count - 1).max(0);

    let ledger = db::ledgers::find_by_root(state.db(), custodian.id, &att.root).await?;
    db::attestations::upsert(
        state.db(),
        custodian.id,
        db::attestations::MirrorRow {
            onchain_id,
            result: att.result,
            timestamp: att.timestamp,
            root: att.root,
            prover: att.prover,
            reserve_sequence: att.reserve_sequence,
            ledger_id: ledger.map(|l| l.id),
        },
    )
    .await?;

    Ok(Json(
        db::attestations::latest(state.db(), custodian.id).await?,
    ))
}

/// `GET /v1/custodians/:slug/attestations`
pub async fn history(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> AppResult<Json<Vec<Attestation>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    let rows = db::attestations::history(state.db(), custodian.id, limit, q.before).await?;
    Ok(Json(rows))
}

/// `GET /v1/custodians/:slug/contract`
///
/// The contract's pinned configuration and counters (verifier + guest image id
/// pinned at construction, admin, pause flag, interface version, attestations
/// written). A live read of the contract — the source of truth.
pub async fn contract_info(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let source = custodian
        .stellar_source
        .clone()
        .or_else(|| custodian.prover_account.clone())
        .ok_or_else(|| AppError::Conflict("custodian has no stellar source configured".into()))?;
    let info = state
        .stellar()
        .contract_info(&source, &custodian.contract_id)
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(Json(json!({
        "contractId": custodian.contract_id,
        "network": custodian.network,
        "admin": info.admin,
        "verifier": info.verifier,
        "imageId": info.image_id,
        "paused": info.paused,
        "version": info.version,
        "count": info.count,
    })))
}

/// `GET /v1/custodians/:slug/attestations/:onchain_id`
pub async fn by_id(
    State(state): State<AppState>,
    Path((slug, onchain_id)): Path<(String, i64)>,
) -> AppResult<Json<Attestation>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    db::attestations::by_onchain_id(state.db(), custodian.id, onchain_id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::NotFound("attestation".into()))
}
