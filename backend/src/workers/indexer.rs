//! Attestation indexer.
//!
//! For each custodian, reads the contract's attestation `count` and backfills any
//! on-chain attestations not yet mirrored into Postgres. The contract is the
//! source of truth; this worker only reflects it so the public API can serve
//! history without a chain round-trip per request.

use crate::db;
use crate::state::AppState;
use crate::stellar::OnchainAttestation;

/// Run one indexing pass over every custodian. Errors on a single custodian are
/// logged and skipped so one bad tenant cannot stall the others.
pub async fn run_once(state: &AppState) {
    let custodians = match db::custodians::list_all(state.db()).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "indexer: failed to list custodians");
            return;
        }
    };

    for custodian in custodians {
        if let Err(e) = index_custodian(state, &custodian).await {
            tracing::warn!(custodian = %custodian.slug, error = %e, "indexer: custodian pass failed");
        }
    }
}

async fn index_custodian(
    state: &AppState,
    custodian: &crate::domain::models::Custodian,
) -> anyhow::Result<()> {
    let Some(source) = custodian
        .stellar_source
        .clone()
        .or_else(|| custodian.prover_account.clone())
    else {
        // No way to read the chain for this tenant yet; nothing to do.
        return Ok(());
    };

    let count = state
        .stellar()
        .attestation_count(&source, &custodian.contract_id)
        .await?;
    if count <= 0 {
        return Ok(());
    }

    let have = db::attestations::max_onchain_id(state.db(), custodian.id).await?;
    let start = have.map(|h| h + 1).unwrap_or(0);

    // Cap how many attestations a single pass backfills. `count` comes from the
    // tenant's own on-chain contract; without a bound, a tenant reporting a huge
    // count would spawn that many serial CLI subprocesses and stall indexing for
    // every other tenant. Progress persists across passes (via `max_onchain_id`),
    // so a real backlog still drains, just over several ticks.
    const MAX_PER_PASS: i64 = 500;
    let end = count.min(start.saturating_add(MAX_PER_PASS));

    for id in start..end {
        let att: Option<OnchainAttestation> = state
            .stellar()
            .attestation_by_id(&source, &custodian.contract_id, id)
            .await?;
        let Some(att) = att else { continue };

        // Link the attestation to the committed ledger that produced its root, if known.
        let ledger_id = db::ledgers::find_by_root(state.db(), custodian.id, &att.root)
            .await?
            .map(|l| l.id);

        db::attestations::upsert(
            state.db(),
            custodian.id,
            db::attestations::MirrorRow {
                onchain_id: id,
                result: att.result,
                timestamp: att.timestamp,
                root: att.root,
                prover: att.prover,
                reserve_sequence: att.reserve_sequence,
                ledger_id,
            },
        )
        .await?;
        tracing::info!(custodian = %custodian.slug, onchain_id = id, "indexer: mirrored attestation");
    }
    Ok(())
}
