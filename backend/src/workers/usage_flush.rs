//! Usage-flush worker (billing foundation).
//!
//! Drains the in-memory [`crate::usage::UsageMeter`] and persists the accumulated
//! request counts into the `api_usage` rollup, incrementing each `(custodian,
//! key, UTC-day)` row. Batching the writes here keeps per-request metering cost to
//! a single in-memory increment. Counts accumulated since the last tick are lost
//! if the process exits before the next flush; a rare lost interval under-counts
//! rather than over-bills, which is the safe direction for usage billing.

use crate::db;
use crate::state::AppState;

pub async fn run_once(state: &AppState) {
    let batch = state.usage().drain();
    if batch.is_empty() {
        return;
    }
    let mut flushed = 0u64;
    let mut failed = 0u64;
    for ((custodian_id, api_key_id), count) in batch {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        match db::usage::add_requests(state.db(), custodian_id, api_key_id, count).await {
            Ok(()) => flushed += count as u64,
            Err(e) => {
                failed += 1;
                tracing::warn!(
                    custodian = %custodian_id,
                    error = %e,
                    "usage flush: failed to persist a rollup increment"
                );
            }
        }
    }
    tracing::debug!(flushed, failed, "usage flush: rollups persisted");
}
