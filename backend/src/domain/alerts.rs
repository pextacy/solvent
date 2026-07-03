//! Coverage-alert computation.
//!
//! Pure, side-effect-free derivation of solvency-monitoring signals from the
//! latest attestation and the most recent reserve snapshots. Both the public
//! `/alerts` read and the webhook dispatcher call this, so a polled status and a
//! pushed status are computed by the *same* code and can never disagree. Every
//! signal is derived from real on-chain-mirrored state; none are synthetic.

use crate::domain::models::{Attestation, ReserveSnapshot};

/// An attestation older than this (seconds) raises a freshness warning. Production
/// proof-of-reserves re-attests on a schedule; a long gap is worth surfacing.
pub const STALE_AFTER_SECS: i64 = 3 * 24 * 60 * 60; // 3 days

/// Severity ranks, worst-first, for deriving the overall status.
pub const SEVERITY_CRITICAL: &str = "critical";
pub const SEVERITY_WARNING: &str = "warning";
pub const SEVERITY_INFO: &str = "info";

/// One derived monitoring signal.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Alert {
    pub severity: String,
    pub code: String,
    pub message: String,
}

/// The full derived report for a custodian at an instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertReport {
    /// Worst severity present, or `ok` when there are no alerts.
    pub status: String,
    pub alerts: Vec<Alert>,
    /// Age of the latest attestation in seconds, or `None` when there is none.
    pub attestation_age_seconds: Option<i64>,
}

impl AlertReport {
    /// A stable identity for this report's *content*, used to detect transitions.
    /// Captures the overall status and the sorted set of active `severity:code`
    /// pairs — so a newly-raised or newly-cleared alert is a transition even when
    /// the overall status label is unchanged. The human messages (which embed
    /// volatile numbers like ages and balances) are deliberately excluded so the
    /// fingerprint does not churn every time an age ticks up by a second.
    pub fn fingerprint(&self) -> String {
        let mut codes: Vec<String> = self
            .alerts
            .iter()
            .map(|a| format!("{}:{}", a.severity, a.code))
            .collect();
        codes.sort();
        format!("{}|{}", self.status, codes.join(","))
    }
}

/// Compute the alert report from the latest attestation and up to the two most
/// recent reserve snapshots (newest first), as of `now` (unix seconds).
pub fn compute(
    attestation: Option<&Attestation>,
    snaps: &[ReserveSnapshot],
    now: i64,
) -> AlertReport {
    let mut alerts: Vec<Alert> = Vec::new();
    let push = |alerts: &mut Vec<Alert>, severity: &str, code: &str, message: String| {
        alerts.push(Alert {
            severity: severity.to_string(),
            code: code.to_string(),
            message,
        });
    };

    match attestation {
        None => push(
            &mut alerts,
            SEVERITY_CRITICAL,
            "no_attestation",
            "No solvency attestation has been written yet.".into(),
        ),
        Some(a) if !a.result => push(
            &mut alerts,
            SEVERITY_CRITICAL,
            "insolvent",
            format!(
                "Attestation #{} reports reserves do NOT cover liabilities.",
                a.onchain_id
            ),
        ),
        Some(a) => {
            let age = now - a.timestamp;
            if age > STALE_AFTER_SECS {
                push(
                    &mut alerts,
                    SEVERITY_WARNING,
                    "stale_attestation",
                    format!(
                        "The latest solvency proof is {} days old; a fresh re-attestation is due.",
                        age / 86_400
                    ),
                );
            }
            // Reserves observed before the proof's bound sequence means the latest
            // snapshot predates the attested read — worth a fresh snapshot.
            if let Some(s) = snaps.first() {
                if s.sequence < a.reserve_sequence {
                    push(
                        &mut alerts,
                        SEVERITY_INFO,
                        "reserves_predate_bound",
                        format!(
                            "Latest reserve snapshot (ledger {}) predates the attested reserve sequence ({}).",
                            s.sequence, a.reserve_sequence
                        ),
                    );
                }
            }
        }
    }

    // A drop in total backing between the two most recent snapshots.
    if let (Some(latest), Some(prev)) = (snaps.first(), snaps.get(1)) {
        if latest.total_stroops < prev.total_stroops {
            push(
                &mut alerts,
                SEVERITY_WARNING,
                "reserves_decreased",
                format!(
                    "Total reserves fell from {} to {} stroops between the last two snapshots.",
                    prev.total_stroops, latest.total_stroops
                ),
            );
        }
    }

    let status = if alerts.iter().any(|a| a.severity == SEVERITY_CRITICAL) {
        SEVERITY_CRITICAL
    } else if alerts.iter().any(|a| a.severity == SEVERITY_WARNING) {
        SEVERITY_WARNING
    } else {
        "ok"
    };

    AlertReport {
        status: status.to_string(),
        alerts,
        attestation_age_seconds: attestation.map(|a| now - a.timestamp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    fn att(onchain_id: i64, result: bool, timestamp: i64, reserve_sequence: i64) -> Attestation {
        Attestation {
            id: Uuid::nil(),
            custodian_id: Uuid::nil(),
            onchain_id,
            result,
            timestamp,
            root: "00".repeat(32),
            prover: "G".to_string(),
            reserve_sequence,
            ledger_id: None,
            mirrored_at: Utc::now(),
        }
    }

    fn snap(sequence: i64, total_stroops: i64) -> ReserveSnapshot {
        ReserveSnapshot {
            id: Uuid::nil(),
            custodian_id: Uuid::nil(),
            sequence,
            total_stroops,
            per_account: serde_json::json!([]),
            per_asset: serde_json::json!([]),
            taken_at: Utc::now(),
        }
    }

    #[test]
    fn no_attestation_is_critical() {
        let r = compute(None, &[], 1_000);
        assert_eq!(r.status, "critical");
        assert_eq!(r.alerts.len(), 1);
        assert_eq!(r.alerts[0].code, "no_attestation");
    }

    #[test]
    fn insolvent_is_critical() {
        let a = att(7, false, 1_000, 10);
        let r = compute(Some(&a), &[], 1_000);
        assert_eq!(r.status, "critical");
        assert_eq!(r.alerts[0].code, "insolvent");
    }

    #[test]
    fn fresh_solvent_is_ok_with_no_alerts() {
        let a = att(1, true, 1_000, 10);
        let r = compute(Some(&a), &[snap(10, 100)], 1_000);
        assert_eq!(r.status, "ok");
        assert!(r.alerts.is_empty());
        assert_eq!(r.attestation_age_seconds, Some(0));
    }

    #[test]
    fn stale_attestation_warns() {
        let a = att(1, true, 0, 10);
        let now = STALE_AFTER_SECS + 86_400; // > 3 days old
        let r = compute(Some(&a), &[snap(10, 100)], now);
        assert_eq!(r.status, "warning");
        assert!(r.alerts.iter().any(|x| x.code == "stale_attestation"));
    }

    #[test]
    fn reserves_decreased_warns() {
        let a = att(1, true, 1_000, 10);
        // newest first: 80 now, was 100 before
        let r = compute(Some(&a), &[snap(12, 80), snap(11, 100)], 1_000);
        assert_eq!(r.status, "warning");
        assert!(r.alerts.iter().any(|x| x.code == "reserves_decreased"));
    }

    #[test]
    fn predate_bound_is_info_only() {
        let a = att(1, true, 1_000, 20);
        // snapshot sequence (15) is before the attested reserve sequence (20)
        let r = compute(Some(&a), &[snap(15, 100)], 1_000);
        assert_eq!(r.status, "ok"); // info does not raise the overall status
        assert!(r.alerts.iter().any(|x| x.code == "reserves_predate_bound"));
    }

    #[test]
    fn fingerprint_changes_on_transition_but_is_age_stable() {
        let solvent = att(1, true, 1_000, 10);
        let ok = compute(Some(&solvent), &[snap(10, 100)], 1_000);
        // Same status, later instant: fingerprint must be identical (no churn).
        let ok_later = compute(Some(&solvent), &[snap(10, 100)], 2_000);
        assert_eq!(ok.fingerprint(), ok_later.fingerprint());

        let insolvent = att(2, false, 1_000, 10);
        let bad = compute(Some(&insolvent), &[snap(10, 100)], 1_000);
        assert_ne!(ok.fingerprint(), bad.fingerprint());
        assert_eq!(ok.status, "ok");
        assert_eq!(bad.status, "critical");
    }
}
