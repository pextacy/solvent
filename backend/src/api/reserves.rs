//! Public reserve reads and the coverage summary.

use std::collections::HashMap;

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

/// `GET /v1/custodians/:slug/reserves/audit`
///
/// The reserve side made independently auditable. `R` is host-attested, not proven
/// in-circuit — but the attestation binds the ledger sequence the reserves were
/// read at, so anyone can re-read the same accounts and reproduce the figure. This
/// endpoint hands back exactly what's needed to do that without trusting the
/// server: each reserve account, its last snapshotted balance, a direct Horizon
/// URL to re-read it, and the attestation's bound reserve sequence. A DB-only read
/// (no live Horizon call), so it is safe to expose publicly.
pub async fn audit(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let accounts = db::reserves::list_accounts(state.db(), custodian.id).await?;
    let snapshot = db::reserves::latest_snapshot(state.db(), custodian.id).await?;
    let attestation = db::attestations::latest(state.db(), custodian.id).await?;
    let horizon = state.config().stellar.horizon_url.clone();

    // Per-account balances come from the latest snapshot's `per_account`
    // (`[{ account, stroops }]`), keyed by account so each row carries its figure.
    let mut balances: HashMap<String, String> = HashMap::new();
    if let Some(snap) = &snapshot {
        if let Some(arr) = snap.per_account.as_array() {
            for e in arr {
                let acct = e.get("account").and_then(|v| v.as_str());
                let stroops = e.get("stroops").and_then(|v| {
                    v.as_i64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_str().map(|s| s.to_string()))
                });
                if let (Some(acct), Some(stroops)) = (acct, stroops) {
                    balances.insert(acct.to_string(), stroops);
                }
            }
        }
    }

    let accounts_json: Vec<Value> = accounts
        .iter()
        .map(|a| {
            json!({
                "account": a.account,
                "label": a.label,
                "balanceStroops": balances.get(&a.account),
                // The verifier re-reads this URL themselves; the balance above is
                // only the cached snapshot value, not a number they must trust.
                "horizonUrl": format!("{horizon}/accounts/{}", a.account),
                // Key-control proof: whether the custodian proved it controls this
                // account's signing key, and the sequence the proof was bound to.
                "controlVerifiedAt": a.control_verified_at,
                "controlSequence": a.control_sequence,
            })
        })
        .collect();

    Ok(Json(json!({
        // The sequence the proof bound the reserves at — re-read at (or audit that
        // each account is unmodified since) this point to reproduce the figure.
        "reserveSequence": attestation.as_ref().map(|a| a.reserve_sequence),
        "attestationId": attestation.as_ref().map(|a| a.onchain_id),
        "network": custodian.network,
        "horizonBase": horizon,
        "snapshotSequence": snapshot.as_ref().map(|s| s.sequence),
        "totalStroops": snapshot.as_ref().map(|s| s.total_stroops.to_string()),
        // Per-asset reserve disclosure: native (counted toward coverage) plus every
        // other asset the reserve accounts hold. `[{asset, amount}]`.
        "perAsset": snapshot.as_ref().map(|s| s.per_asset.clone()),
        "accounts": accounts_json,
    })))
}
