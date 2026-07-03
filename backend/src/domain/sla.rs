//! Solvency SLA / trust-score computation.
//!
//! A public, verifiable summary of a custodian's attestation track record,
//! derived purely from the mirrored on-chain attestation history — the contract
//! is the source of truth, this only aggregates it. It answers the question a
//! counterparty actually asks: "how consistently has this custodian *proven*
//! solvency, and how fresh is the latest proof?" Nothing here is asserted; every
//! number is a count or ratio over real attestations.

use crate::domain::models::Attestation;

/// A computed solvency track record over an attestation history.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlaReport {
    /// Total attestations written on-chain and mirrored.
    pub total_attestations: u64,
    /// How many reported `R >= L` (solvent).
    pub solvent_attestations: u64,
    /// How many reported insolvent.
    pub insolvent_attestations: u64,
    /// Fraction of attestations that were solvent, in basis points (0..=10000),
    /// so JS clients get an exact integer rather than a lossy float.
    pub solvency_rate_bps: u32,
    /// Consecutive solvent attestations ending at the latest one (0 if the latest
    /// is insolvent or there are none).
    pub current_solvent_streak: u64,
    /// Longest run of consecutive solvent attestations anywhere in the history.
    pub longest_solvent_streak: u64,
    /// Unix timestamp of the earliest attestation, or `None` if there are none.
    pub first_attestation_unix: Option<i64>,
    /// Unix timestamp of the latest attestation, or `None`.
    pub latest_attestation_unix: Option<i64>,
    /// Whether the latest attestation reports solvent.
    pub latest_solvent: Option<bool>,
    /// Age of the latest attestation in seconds as of `now`.
    pub latest_age_seconds: Option<i64>,
    /// Whether the latest attestation is within the freshness window.
    pub fresh: bool,
}

/// An attestation older than this is considered stale for the `fresh` flag. Kept
/// in step with [`crate::domain::alerts::STALE_AFTER_SECS`].
pub const FRESH_WINDOW_SECS: i64 = crate::domain::alerts::STALE_AFTER_SECS;

/// Compute the SLA report. `history` may be in any order; this sorts a copy by
/// `onchain_id` ascending (the on-chain write order) before deriving streaks.
pub fn compute(history: &[Attestation], now: i64) -> SlaReport {
    let total = history.len() as u64;
    if total == 0 {
        return SlaReport {
            total_attestations: 0,
            solvent_attestations: 0,
            insolvent_attestations: 0,
            solvency_rate_bps: 0,
            current_solvent_streak: 0,
            longest_solvent_streak: 0,
            first_attestation_unix: None,
            latest_attestation_unix: None,
            latest_solvent: None,
            latest_age_seconds: None,
            fresh: false,
        };
    }

    let mut ordered: Vec<&Attestation> = history.iter().collect();
    ordered.sort_by_key(|a| a.onchain_id);

    let solvent = ordered.iter().filter(|a| a.result).count() as u64;
    let insolvent = total - solvent;

    // Streaks over the on-chain write order.
    let mut longest = 0u64;
    let mut run = 0u64;
    for a in &ordered {
        if a.result {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    // Current streak = trailing run of solvent attestations.
    let mut current = 0u64;
    for a in ordered.iter().rev() {
        if a.result {
            current += 1;
        } else {
            break;
        }
    }

    // bps = round(solvent / total * 10000), integer-only to stay exact.
    let solvency_rate_bps = ((solvent * 10_000 + total / 2) / total) as u32;

    let first = ordered.first().map(|a| a.timestamp);
    let latest = ordered.last().copied();
    let latest_ts = latest.map(|a| a.timestamp);
    let latest_age = latest_ts.map(|t| now - t);
    let fresh = latest_age
        .map(|age| age <= FRESH_WINDOW_SECS)
        .unwrap_or(false);

    SlaReport {
        total_attestations: total,
        solvent_attestations: solvent,
        insolvent_attestations: insolvent,
        solvency_rate_bps,
        current_solvent_streak: current,
        longest_solvent_streak: longest,
        first_attestation_unix: first,
        latest_attestation_unix: latest_ts,
        latest_solvent: latest.map(|a| a.result),
        latest_age_seconds: latest_age,
        fresh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn att(onchain_id: i64, result: bool, timestamp: i64) -> Attestation {
        Attestation {
            id: Uuid::nil(),
            custodian_id: Uuid::nil(),
            onchain_id,
            result,
            timestamp,
            root: "00".repeat(32),
            prover: "G".to_string(),
            reserve_sequence: 1,
            ledger_id: None,
            mirrored_at: Utc::now(),
        }
    }

    #[test]
    fn empty_history() {
        let r = compute(&[], 1_000);
        assert_eq!(r.total_attestations, 0);
        assert_eq!(r.solvency_rate_bps, 0);
        assert!(!r.fresh);
        assert_eq!(r.latest_solvent, None);
    }

    #[test]
    fn all_solvent_is_full_rate_and_fresh() {
        let h = vec![att(1, true, 0), att(2, true, 100), att(3, true, 200)];
        let r = compute(&h, 200);
        assert_eq!(r.total_attestations, 3);
        assert_eq!(r.solvent_attestations, 3);
        assert_eq!(r.solvency_rate_bps, 10_000);
        assert_eq!(r.current_solvent_streak, 3);
        assert_eq!(r.longest_solvent_streak, 3);
        assert_eq!(r.latest_solvent, Some(true));
        assert_eq!(r.latest_age_seconds, Some(0));
        assert!(r.fresh);
    }

    #[test]
    fn streaks_and_rate_with_a_gap() {
        // order: T T F T T  -> solvent 4/5, longest run 2, current 2
        let h = vec![
            att(1, true, 0),
            att(2, true, 1),
            att(3, false, 2),
            att(4, true, 3),
            att(5, true, 4),
        ];
        let r = compute(&h, 4);
        assert_eq!(r.solvent_attestations, 4);
        assert_eq!(r.insolvent_attestations, 1);
        assert_eq!(r.solvency_rate_bps, 8_000);
        assert_eq!(r.longest_solvent_streak, 2);
        assert_eq!(r.current_solvent_streak, 2);
    }

    #[test]
    fn current_streak_zero_when_latest_insolvent() {
        let h = vec![att(1, true, 0), att(2, false, 1)];
        let r = compute(&h, 1);
        assert_eq!(r.current_solvent_streak, 0);
        assert_eq!(r.longest_solvent_streak, 1);
        assert_eq!(r.latest_solvent, Some(false));
    }

    #[test]
    fn unordered_input_is_sorted_by_onchain_id() {
        // Same data, shuffled: result must match the ordered case.
        let h = vec![
            att(5, true, 4),
            att(1, true, 0),
            att(3, false, 2),
            att(2, true, 1),
            att(4, true, 3),
        ];
        let r = compute(&h, 4);
        assert_eq!(r.current_solvent_streak, 2);
        assert_eq!(r.longest_solvent_streak, 2);
        assert_eq!(r.first_attestation_unix, Some(0));
        assert_eq!(r.latest_attestation_unix, Some(4));
    }

    #[test]
    fn staleness_flag() {
        let h = vec![att(1, true, 0)];
        let r = compute(&h, FRESH_WINDOW_SECS + 1);
        assert!(!r.fresh);
        assert_eq!(r.latest_age_seconds, Some(FRESH_WINDOW_SECS + 1));
    }

    #[test]
    fn rate_rounds_half_up() {
        // 1 of 3 solvent = 3333.33.. -> 3333 bps
        let h = vec![att(1, true, 0), att(2, false, 1), att(3, false, 2)];
        let r = compute(&h, 2);
        assert_eq!(r.solvency_rate_bps, 3_333);
    }
}
