//! Public inclusion check.
//!
//! Flow: resolve the latest attestation (the on-chain root), find the customer in
//! the committed ledger that produced that root, assemble their Merkle path from
//! the stored nodes, then recompute the root with the shared `solvent_crypto` —
//! the SAME Poseidon2 the contract runs. A wrong balance or excluded id yields a
//! real `false`. With `onchain: true`, the contract is additionally asked for the
//! authoritative verdict.

use axum::extract::{Path, State};
use axum::Json;

use crate::api::custodian_or_404;
use crate::api::dto::{InclusionReceipt, InclusionRequest, InclusionResponse};
use crate::db;
use crate::domain::inclusion::{assemble_path, path_coords, path_to_scval_json, verify_inclusion};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// `POST /v1/custodians/:slug/inclusion`
pub async fn check(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Json(req): Json<InclusionRequest>,
) -> AppResult<Json<InclusionResponse>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    let balance = req.validated_balance()?;

    // The latest mirrored attestation is the on-chain root we check against. No
    // attestation yet is a real empty state, not an "excluded" answer.
    let Some(att) = db::attestations::latest(state.db(), custodian.id).await? else {
        return Ok(Json(InclusionResponse {
            status: "no_attestation".into(),
            included: false,
            leaf_index: None,
            checked_balance: None,
            ledger_balance: None,
            root: None,
            onchain_included: None,
            receipt: None,
        }));
    };

    // Find the committed ledger that produced this root, and the customer in it.
    let ledger = match att.ledger_id {
        Some(id) => db::ledgers::find(state.db(), id).await?,
        None => db::ledgers::find_by_root(state.db(), custodian.id, &att.root).await?,
    };
    let Some(ledger) = ledger else {
        // We have an attestation but not the ledger that backs it — cannot serve a
        // path. Surface honestly rather than guessing.
        return Err(AppError::Conflict(
            "no committed ledger matches the latest attested root".into(),
        ));
    };

    let Some(entry) =
        db::ledgers::find_entry(state.db(), ledger.id, req.customer_id.trim()).await?
    else {
        return Ok(Json(InclusionResponse {
            status: "not_in_ledger".into(),
            included: false,
            leaf_index: None,
            checked_balance: Some(balance.to_string()),
            ledger_balance: None,
            root: Some(att.root.clone()),
            onchain_included: None,
            receipt: None,
        }));
    };

    // Assemble the path from stored nodes and recompute against the attested root.
    let top = db::ledgers::max_level(state.db(), ledger.id)
        .await?
        .ok_or_else(|| AppError::Conflict("ledger has no Merkle nodes; re-commit it".into()))?;
    let coords: Vec<(i32, i64)> = path_coords(entry.leaf_index, top)
        .into_iter()
        .map(|(l, i, _)| (l, i))
        .collect();
    let nodes = db::ledgers::fetch_nodes(state.db(), ledger.id, &coords).await?;
    let path = assemble_path(entry.leaf_index, top, &nodes)?;
    let included = verify_inclusion(entry.leaf_index, balance, &path, &att.root)?;

    // The path in the contract's `InclusionStep` shape — used both for the
    // optional on-chain re-verification and for the portable receipt below.
    let path_scval = path_to_scval_json(&path);

    // Optional authoritative on-chain re-verification.
    let onchain_included = if req.onchain {
        let source = custodian
            .stellar_source
            .clone()
            .or_else(|| custodian.prover_account.clone())
            .ok_or_else(|| {
                AppError::Conflict("custodian has no stellar source configured".into())
            })?;
        let v = state
            .stellar()
            .check_inclusion(
                &source,
                &custodian.contract_id,
                entry.leaf_index as u64,
                balance,
                &path_scval.to_string(),
            )
            .await
            .map_err(|e| AppError::Upstream(e.to_string()))?;
        Some(v)
    } else {
        None
    };

    // Build the self-contained, independently-verifiable receipt. A third party
    // runs `onchain_verify_command` against the contract and gets the same verdict
    // without trusting this server — the chain is the source of truth. The source
    // account is the verifier's own; the read is a simulation that never signs.
    let verify_source = custodian
        .prover_account
        .clone()
        .or_else(|| custodian.stellar_source.clone())
        .unwrap_or_else(|| "YOUR_STELLAR_ACCOUNT".to_string());
    let onchain_verify_command = format!(
        "stellar contract invoke --network {network} --source-account {source} \
--send no --id {contract} -- check_inclusion --id {leaf} --balance {balance} --path '{path}'",
        network = custodian.network,
        source = verify_source,
        contract = custodian.contract_id,
        leaf = entry.leaf_index,
        balance = balance,
        path = path_scval,
    );
    let receipt = InclusionReceipt {
        customer_id: req.customer_id.trim().to_string(),
        leaf_index: entry.leaf_index,
        balance: balance.to_string(),
        root: att.root.clone(),
        attestation_id: att.onchain_id,
        reserve_sequence: att.reserve_sequence,
        attestation_timestamp: att.timestamp,
        contract_id: custodian.contract_id.clone(),
        network: custodian.network.clone(),
        path: path_scval,
        onchain_verify_command,
    };

    Ok(Json(InclusionResponse {
        status: "checked".into(),
        included,
        leaf_index: Some(entry.leaf_index),
        checked_balance: Some(balance.to_string()),
        // The customer's own stored balance, shown only to explain a mismatch.
        ledger_balance: Some(entry.balance.to_string()),
        root: Some(att.root),
        onchain_included,
        receipt: Some(receipt),
    }))
}
