//! Reserve monitor.
//!
//! Periodically reads each custodian's configured reserve accounts live from
//! Stellar at the latest ledger sequence and records a snapshot. The sequence is
//! stored with the snapshot so anyone can re-read the same accounts and reproduce
//! the total — a reserve figure is never asserted.

use serde_json::json;

use crate::db;
use crate::state::AppState;

pub async fn run_once(state: &AppState) {
    let custodians = match db::custodians::list_all(state.db()).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "reserve monitor: failed to list custodians");
            return;
        }
    };

    for custodian in custodians {
        if let Err(e) = snapshot(state, &custodian).await {
            tracing::warn!(custodian = %custodian.slug, error = %e, "reserve monitor: snapshot failed");
        }
    }
}

async fn snapshot(
    state: &AppState,
    custodian: &crate::domain::models::Custodian,
) -> anyhow::Result<()> {
    let accounts = db::reserves::account_ids(state.db(), custodian.id).await?;
    if accounts.is_empty() {
        return Ok(());
    }

    let read = state.stellar().read_reserves(&accounts).await?;
    let per_account = json!(read
        .per_account
        .iter()
        .map(|(a, s)| json!({ "account": a, "stroops": s }))
        .collect::<Vec<_>>());
    let per_asset = json!(read
        .per_asset
        .iter()
        .map(|(asset, amount)| json!({ "asset": asset, "amount": amount.to_string() }))
        .collect::<Vec<_>>());
    let total_stroops = i64::try_from(read.total_stroops)
        .map_err(|_| anyhow::anyhow!("reserve total exceeds i64"))?;

    // Skip recording when the backing is unchanged from the latest snapshot. The
    // monitor runs on a short interval but balances rarely move, so without this
    // the table would grow without bound storing identical rows. The ledger
    // sequence advances every few seconds, so it is deliberately NOT part of the
    // comparison — only the total and the per-account breakdown are. The manual
    // operator snapshot endpoint always records, unconditionally.
    if let Some(prev) = db::reserves::latest_snapshot(state.db(), custodian.id).await? {
        if prev.total_stroops == total_stroops && prev.per_account == per_account {
            tracing::debug!(
                custodian = %custodian.slug,
                "reserve monitor: backing unchanged, skipping snapshot"
            );
            return Ok(());
        }
    }

    db::reserves::insert_snapshot(
        state.db(),
        custodian.id,
        db::reserves::NewSnapshot {
            sequence: read.sequence as i64,
            total_stroops,
            per_account,
            per_asset,
        },
    )
    .await?;
    tracing::info!(
        custodian = %custodian.slug,
        sequence = read.sequence,
        total = read.total_stroops,
        "reserve monitor: snapshot taken"
    );
    Ok(())
}
