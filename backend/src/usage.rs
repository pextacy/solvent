//! In-memory API usage meter (billing foundation).
//!
//! Every authenticated per-custodian request increments a counter keyed by
//! `(custodian_id, api_key_id)`. A background worker periodically drains the
//! accumulated counts into the `api_usage` rollup table. Counting in memory and
//! flushing in batches keeps the per-request cost to a single map increment
//! instead of a database write, so metering never sits on the hot path — while
//! still producing a durable, per-key, per-day usage record a custodian can be
//! billed from.

use std::collections::HashMap;
use std::sync::Mutex;

use uuid::Uuid;

/// Accumulates request counts per `(custodian_id, api_key_id)` until drained.
#[derive(Default)]
pub struct UsageMeter {
    counts: Mutex<HashMap<(Uuid, Uuid), u64>>,
}

impl UsageMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one billable request. Never blocks meaningfully (a single map
    /// increment under a short-lived lock) and never fails a request: a poisoned
    /// lock is ignored rather than propagated.
    pub fn record(&self, custodian_id: Uuid, api_key_id: Uuid) {
        if let Ok(mut counts) = self.counts.lock() {
            *counts.entry((custodian_id, api_key_id)).or_insert(0) += 1;
        }
    }

    /// Atomically take the accumulated counts, leaving the meter empty. The caller
    /// (the flush worker) persists them; if the persist fails the counts are lost
    /// rather than double-counted — acceptable for usage metering, where a rare
    /// dropped flush is preferable to over-billing.
    pub fn drain(&self) -> Vec<((Uuid, Uuid), u64)> {
        match self.counts.lock() {
            Ok(mut counts) => std::mem::take(&mut *counts).into_iter().collect(),
            Err(_) => Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn pending_keys(&self) -> usize {
        self.counts.lock().map(|c| c.len()).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_aggregates_per_key() {
        let m = UsageMeter::new();
        let c = Uuid::from_u128(1);
        let k1 = Uuid::from_u128(2);
        let k2 = Uuid::from_u128(3);
        m.record(c, k1);
        m.record(c, k1);
        m.record(c, k2);
        assert_eq!(m.pending_keys(), 2);

        let mut drained = m.drain();
        drained.sort_by_key(|((_, k), _)| *k);
        assert_eq!(drained, vec![((c, k1), 2), ((c, k2), 1)]);

        // Drain leaves the meter empty.
        assert_eq!(m.pending_keys(), 0);
        assert!(m.drain().is_empty());
    }

    #[test]
    fn separate_custodians_do_not_merge() {
        let m = UsageMeter::new();
        let (c1, c2, k) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(9));
        m.record(c1, k);
        m.record(c2, k);
        assert_eq!(m.pending_keys(), 2);
    }
}
