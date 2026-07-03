//! Subscription plan tiers and the quota limits they gate (monetization).
//!
//! A custodian's `plan` is a plain string column; this module is the single source
//! of truth for what each tier allows. Unknown or malformed plan values resolve to
//! the most restrictive limits, so a bad value can never grant more than `free`.

/// The recognized tiers, least to most capable.
pub const PLAN_FREE: &str = "free";
pub const PLAN_PRO: &str = "pro";
pub const PLAN_ENTERPRISE: &str = "enterprise";

/// All recognized plan names (for admin validation).
pub const KNOWN_PLANS: [&str; 3] = [PLAN_FREE, PLAN_PRO, PLAN_ENTERPRISE];

/// Whether `plan` is a recognized tier.
pub fn is_valid_plan(plan: &str) -> bool {
    KNOWN_PLANS.contains(&plan)
}

/// How many webhook endpoints a plan may register. `None` means unlimited. Free
/// (and any unrecognized value) gets the most restrictive quota.
pub fn webhook_endpoint_limit(plan: &str) -> Option<usize> {
    match plan {
        PLAN_ENTERPRISE => None,
        PLAN_PRO => Some(10),
        _ => Some(1), // free + anything unrecognized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotas_increase_with_tier() {
        assert_eq!(webhook_endpoint_limit(PLAN_FREE), Some(1));
        assert_eq!(webhook_endpoint_limit(PLAN_PRO), Some(10));
        assert_eq!(webhook_endpoint_limit(PLAN_ENTERPRISE), None);
    }

    #[test]
    fn unknown_plan_is_most_restrictive() {
        assert_eq!(webhook_endpoint_limit("platinum"), Some(1));
        assert_eq!(webhook_endpoint_limit(""), Some(1));
        assert!(!is_valid_plan("platinum"));
        assert!(is_valid_plan(PLAN_PRO));
    }
}
