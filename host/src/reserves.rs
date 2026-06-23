//! Phase 4 — reserve binding to live Stellar testnet balances.
//!
//! The reserve total `R` is read live from a fixed set of real Stellar accounts
//! at a fixed ledger sequence, then bound into the proof as an authenticated
//! input. The sequence travels with the attestation so anyone can re-read the
//! same accounts and reproduce `R`. Never an asserted figure.

use anyhow::{anyhow, bail, Context, Result};

const HORIZON: &str = "https://horizon-testnet.stellar.org";

fn http_get_json(url: &str) -> Result<serde_json::Value> {
    let body = ureq::get(url)
        .call()
        .with_context(|| format!("GET {url}"))?
        .into_string()?;
    Ok(serde_json::from_str(&body)?)
}

/// Parse an XLM amount string (`"10000.0000000"`) into integer stroops
/// (1 XLM = 10^7 stroops), without floating point.
pub fn xlm_to_stroops(s: &str) -> Result<u64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let whole: u64 = whole.parse().with_context(|| format!("whole part of {s}"))?;
    let mut frac = frac.to_string();
    frac.truncate(7);
    while frac.len() < 7 {
        frac.push('0');
    }
    let frac: u64 = frac.parse().unwrap_or(0);
    whole
        .checked_mul(10_000_000)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| anyhow!("stroop overflow for {s}"))
}

/// The latest closed ledger sequence on testnet — the fixed point the reserves
/// are read at, recorded with the attestation so anyone can re-read.
pub fn latest_ledger_sequence() -> Result<u32> {
    let v = http_get_json(&format!("{HORIZON}/ledgers?order=desc&limit=1"))?;
    v["_embedded"]["records"][0]["sequence"]
        .as_u64()
        .map(|s| s as u32)
        .ok_or_else(|| anyhow!("could not read latest ledger sequence"))
}

/// Native (XLM) balance of an account in stroops, plus the ledger at which the
/// account was last modified. The `last_modified_ledger` lets an auditor confirm
/// the reserve balance has not moved since the read — the basis for reproducing
/// `R` at the recorded sequence.
pub fn account_native_stroops(account: &str) -> Result<(u64, u32)> {
    let v = http_get_json(&format!("{HORIZON}/accounts/{account}"))?;
    let last_modified = v["last_modified_ledger"]
        .as_u64()
        .ok_or_else(|| anyhow!("no last_modified_ledger for {account}"))? as u32;
    let balances = v["balances"]
        .as_array()
        .ok_or_else(|| anyhow!("no balances for {account}"))?;
    let mut total = 0u64;
    for b in balances {
        if b["asset_type"].as_str() == Some("native") {
            if let Some(s) = b["balance"].as_str() {
                total = total
                    .checked_add(xlm_to_stroops(s)?)
                    .ok_or_else(|| anyhow!("stroop overflow summing balances for {account}"))?;
            }
        }
    }
    Ok((total, last_modified))
}

/// A live reserve read: the total in stroops, the ledger sequence it was bound
/// at, and the per-account breakdown `(account, stroops, last_modified_ledger)`.
pub struct ReserveRead {
    pub total: u64,
    pub sequence: u32,
    pub per_account: Vec<(String, u64, u32)>,
}

/// Read the reserve account list (one `G...` per line, `#` comments) and sum the
/// live native balances, binding `R` to a fixed ledger sequence.
///
/// The ledger sequence is read AFTER the balances, so it is an upper bound on
/// every balance read: each summed balance is current as of at most `sequence`,
/// and no reserve account was modified later than `sequence`. Together with the
/// per-account `last_modified_ledger`, that makes `R` reproducible — an auditor
/// re-reading the same accounts gets the same `R` as long as their
/// `last_modified_ledger` is unchanged. `R` is never an asserted figure.
pub fn read_reserves(path: &str) -> Result<ReserveRead> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
    let accounts: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect();
    if accounts.is_empty() {
        return Err(anyhow!("no reserve accounts in {path}"));
    }
    let mut per_account = Vec::new();
    let mut total = 0u64;
    let mut max_modified = 0u32;
    for a in accounts {
        let (bal, modified) = account_native_stroops(&a)?;
        total = total
            .checked_add(bal)
            .ok_or_else(|| anyhow!("reserve total overflow"))?;
        max_modified = max_modified.max(modified);
        per_account.push((a, bal, modified));
    }
    // Bind to a fixed sequence read after the balances (ledgers are monotonic, so
    // this is >= every balance read). The defensive check below can only fire if
    // Horizon returned inconsistent data; in normal operation `max_modified` is
    // always <= `sequence`.
    let sequence = latest_ledger_sequence()?;
    if max_modified > sequence {
        bail!(
            "a reserve account was modified at ledger {max_modified}, after the recorded \
             sequence {sequence}; re-read the reserves to bind a consistent R"
        );
    }
    Ok(ReserveRead {
        total,
        sequence,
        per_account,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_number_xlm() {
        assert_eq!(xlm_to_stroops("10").unwrap(), 100_000_000);
        assert_eq!(xlm_to_stroops("0").unwrap(), 0);
        assert_eq!(xlm_to_stroops("1").unwrap(), 10_000_000);
    }

    #[test]
    fn one_stroop_is_smallest_unit() {
        assert_eq!(xlm_to_stroops("0.0000001").unwrap(), 1);
    }

    #[test]
    fn fractional_xlm() {
        assert_eq!(xlm_to_stroops("1.5").unwrap(), 15_000_000);
        assert_eq!(xlm_to_stroops("2.5").unwrap(), 25_000_000);
        assert_eq!(xlm_to_stroops("10000.0000000").unwrap(), 100_000_000_000);
    }

    #[test]
    fn short_fraction_is_right_padded() {
        // "0.5" means 5_000_000 stroops, not 5 — the fraction scales to 7 digits.
        assert_eq!(xlm_to_stroops("0.5").unwrap(), 5_000_000);
        assert_eq!(xlm_to_stroops("0.25").unwrap(), 2_500_000);
    }

    #[test]
    fn long_fraction_is_truncated_to_seven_digits() {
        // Excess precision beyond 7 digits is dropped (stroops are the floor unit).
        assert_eq!(xlm_to_stroops("1.123456789").unwrap(), 11_234_567);
    }

    #[test]
    fn trailing_dot_is_zero_fraction() {
        assert_eq!(xlm_to_stroops("7.").unwrap(), 70_000_000);
    }

    #[test]
    fn overflow_is_error() {
        // A whole part beyond u64 stroops must error, not wrap.
        assert!(xlm_to_stroops("18446744073709551616").is_err());
    }

    #[test]
    fn non_numeric_whole_is_error() {
        assert!(xlm_to_stroops("abc").is_err());
    }
}
