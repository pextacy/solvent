//! Public transparency report.
//!
//! One consolidated, downloadable artifact a third party (or an integrating app)
//! can consume: the current solvency verdict from the latest on-chain attestation,
//! the reserve side with Horizon self-read URLs, a freshness status, and an honest
//! disclaimer about what is proven vs. host-attested. This is the on-demand
//! downloadable report that real proof-of-reserves services offer — here backed by
//! a real on-chain ZK attestation, and assembled DB-only so it is cheap to serve.

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::db;
use crate::error::AppResult;
use crate::state::AppState;

/// `GET /v1/custodians/:slug/transparency`
pub async fn report(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let attestation = db::attestations::latest(state.db(), custodian.id).await?;
    let snapshot = db::reserves::latest_snapshot(state.db(), custodian.id).await?;
    let accounts = db::reserves::list_accounts(state.db(), custodian.id).await?;
    let horizon = state.config().stellar.horizon_url.clone();
    let now = Utc::now().timestamp();

    // Freshness status, derived from the latest attestation. `verified` = a current
    // solvent attestation; `insolvent` = an attestation that reports R < L;
    // `unattested` = none written yet. The age lets a consumer decide if it is
    // recent enough for its own policy (this endpoint sets no arbitrary TTL).
    let (status, attestation_age_seconds) = match &attestation {
        Some(a) if a.result => ("verified", Some(now - a.timestamp)),
        Some(a) => ("insolvent", Some(now - a.timestamp)),
        None => ("unattested", None),
    };

    // Whether the latest reserve snapshot was read at or after the attestation's
    // bound sequence — i.e. the reserves have been observed at the proven point or
    // later, so the figure is reproducible against current chain state.
    let reserves_cover_bound = match (&attestation, &snapshot) {
        (Some(a), Some(s)) => Some(s.sequence >= a.reserve_sequence),
        _ => None,
    };

    // Per-account balances from the latest snapshot (`[{ account, stroops }]`).
    let accounts_json: Vec<Value> = accounts
        .iter()
        .map(|acc| {
            let balance = snapshot.as_ref().and_then(|s| {
                s.per_account.as_array().and_then(|arr| {
                    arr.iter()
                        .find(|e| e.get("account").and_then(|v| v.as_str()) == Some(&acc.account))
                        .and_then(|e| e.get("stroops"))
                        .and_then(|v| {
                            v.as_i64()
                                .map(|n| n.to_string())
                                .or_else(|| v.as_str().map(|s| s.to_string()))
                        })
                })
            });
            json!({
                "account": acc.account,
                "label": acc.label,
                "balanceStroops": balance,
                "horizonUrl": format!("{horizon}/accounts/{}", acc.account),
            })
        })
        .collect();

    let explorer = format!(
        "https://stellar.expert/explorer/{}/contract/{}",
        custodian.network, custodian.contract_id
    );

    Ok(Json(json!({
        "custodian": custodian.slug,
        "network": custodian.network,
        "generatedAtUnix": now,
        "status": status,
        "attestationAgeSeconds": attestation_age_seconds,
        "solvency": attestation.as_ref().map(|a| json!({
            "verdict": a.result,
            "attestationId": a.onchain_id,
            "root": a.root,
            "timestamp": a.timestamp,
            "reserveSequence": a.reserve_sequence,
            "prover": a.prover,
            "contractId": custodian.contract_id,
            "contractExplorer": explorer,
        })),
        "reserves": {
            "totalStroops": snapshot.as_ref().map(|s| s.total_stroops.to_string()),
            "snapshotSequence": snapshot.as_ref().map(|s| s.sequence),
            "readAtOrAfterBoundSequence": reserves_cover_bound,
            "accounts": accounts_json,
        },
        // How anyone re-verifies this report independently — the chain is the
        // source of truth, not this server.
        "verify": {
            "contractLatest": format!(
                "stellar contract invoke --network {} --source-account YOUR_STELLAR_ACCOUNT --send no --id {} -- latest",
                custodian.network, custodian.contract_id
            ),
            "reserveAudit": format!("/v1/custodians/{}/reserves/audit", custodian.slug),
            "inclusion": format!("/v1/custodians/{}/inclusion", custodian.slug),
            "badge": format!("/v1/custodians/{}/badge.svg", custodian.slug),
        },
        // The honest framing, carried in the artifact itself so it travels with it.
        "disclaimer": "The proof establishes that every committed balance is non-negative, \
    that the liability total L is the true sum of committed balances, and that R >= L — verified \
    on-chain by the Soroban contract. R is a host-attested input bound to a ledger sequence and \
    publicly re-readable (see reserves.accounts), NOT proven in-circuit. The customer ledger is \
    generated, not real customers. The contract is the source of truth.",
    })))
}
