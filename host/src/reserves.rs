//! Phase 4 — reserve binding to live Stellar testnet balances.
//!
//! The reserve total `R` is read live from a fixed set of real Stellar accounts
//! at a fixed ledger sequence, then bound into the proof as an authenticated
//! input. The sequence travels with the attestation so anyone can re-read the
//! same accounts and reproduce `R`. Never an asserted figure.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};

/// Default Horizon endpoint. Overridable at runtime via `HORIZON_URL` so an
/// operator can point at a private/mirror Horizon (or a non-testnet network)
/// without a rebuild — see `horizon_base()`.
const HORIZON_DEFAULT: &str = "https://horizon-testnet.stellar.org";

// Network resilience: Horizon is a remote dependency on the proof's critical
// path (R is read live), so every read must time out rather than hang, and must
// tolerate transient blips rather than abort a whole attestation.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ATTEMPTS: u32 = 4;
const BACKOFF_BASE: Duration = Duration::from_millis(500);

/// The Horizon base URL: `HORIZON_URL` if set and non-empty, else the testnet
/// default. Trailing slashes are trimmed so callers can join paths uniformly.
fn horizon_base() -> String {
    let base = std::env::var("HORIZON_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| HORIZON_DEFAULT.to_string());
    base.trim_end_matches('/').to_string()
}

/// A shared agent with explicit connect + read timeouts, so a stalled Horizon
/// can never block a read indefinitely (the bare `ureq::get` had no timeout).
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(READ_TIMEOUT)
        .build()
}

/// GET a JSON document with bounded retries and simple linear backoff.
///
/// Retries only *transient* failures — a transport error (DNS/connect/read,
/// including timeouts) or a 5xx server status. A 4xx (e.g. a missing account) is
/// a definitive answer and is surfaced immediately, never retried.
fn http_get_json(url: &str) -> Result<serde_json::Value> {
    let agent = agent();
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 1..=MAX_ATTEMPTS {
        match agent.get(url).call() {
            Ok(resp) => {
                let body = resp
                    .into_string()
                    .with_context(|| format!("reading body of GET {url}"))?;
                return serde_json::from_str(&body)
                    .with_context(|| format!("parsing JSON from GET {url}"));
            }
            // A 4xx is a definitive negative answer — do not retry it.
            Err(ureq::Error::Status(code, resp)) if (400..500).contains(&code) => {
                bail!(
                    "GET {url} returned {code}: {}",
                    resp.into_string().unwrap_or_default()
                );
            }
            // 5xx (server) and transport errors (timeouts, connection resets,
            // DNS) are transient: retry with backoff, remembering the last error.
            Err(e) => {
                last_err = Some(anyhow!(e).context(format!("GET {url} (attempt {attempt})")));
                if attempt < MAX_ATTEMPTS {
                    std::thread::sleep(BACKOFF_BASE * attempt);
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("GET {url} failed after {MAX_ATTEMPTS} attempts")))
}

/// Parse an XLM amount string (`"10000.0000000"`) into integer stroops
/// (1 XLM = 10^7 stroops), without floating point.
pub fn xlm_to_stroops(s: &str) -> Result<u64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let whole: u64 = whole
        .parse()
        .with_context(|| format!("whole part of {s}"))?;
    let mut frac = frac.to_string();
    frac.truncate(7);
    while frac.len() < 7 {
        frac.push('0');
    }
    // Propagate a malformed fraction rather than silently treating it as 0, which
    // would understate (and mis-bind) the reserve figure.
    let frac: u64 = frac
        .parse()
        .with_context(|| format!("fraction part of {s}"))?;
    whole
        .checked_mul(10_000_000)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| anyhow!("stroop overflow for {s}"))
}

/// The latest closed ledger sequence on testnet — the fixed point the reserves
/// are read at, recorded with the attestation so anyone can re-read.
pub fn latest_ledger_sequence() -> Result<u32> {
    let v = http_get_json(&format!("{}/ledgers?order=desc&limit=1", horizon_base()))?;
    let seq = v["_embedded"]["records"][0]["sequence"]
        .as_u64()
        .ok_or_else(|| anyhow!("could not read latest ledger sequence"))?;
    // Ledger sequences are u32 on Stellar; reject (not silently wrap) anything
    // Horizon returns that does not fit.
    u32::try_from(seq).map_err(|_| anyhow!("ledger sequence {seq} does not fit u32"))
}

/// A canonical asset identifier as it appears in a reserve breakdown: `"native"`
/// for XLM, or `"CODE:ISSUER"` for an issued (credit) asset. Stable and
/// reproducible so an auditor can match a per-asset figure to a Horizon balance.
pub fn asset_id(b: &serde_json::Value) -> Option<String> {
    match b["asset_type"].as_str()? {
        "native" => Some("native".to_string()),
        "credit_alphanum4" | "credit_alphanum12" => {
            let code = b["asset_code"].as_str()?;
            let issuer = b["asset_issuer"].as_str()?;
            Some(format!("{code}:{issuer}"))
        }
        // Liquidity-pool shares and any future asset type are not a spendable
        // reserve balance; skip them rather than miscount.
        _ => None,
    }
}

/// All asset balances of an account (in their smallest unit — stroops for XLM,
/// 1e-7 units for issued assets), plus the ledger at which the account was last
/// modified. The `last_modified_ledger` lets an auditor confirm the reserve
/// balances have not moved since the read — the basis for reproducing `R` at the
/// recorded sequence. The returned vec carries every asset the account holds
/// (`(asset_id, amount)`); the native (XLM) entry, if any, is included.
pub fn account_balances(account: &str) -> Result<(Vec<(String, u64)>, u32)> {
    let v = http_get_json(&format!("{}/accounts/{account}", horizon_base()))?;
    let last_modified_u64 = v["last_modified_ledger"]
        .as_u64()
        .ok_or_else(|| anyhow!("no last_modified_ledger for {account}"))?;
    // Ledger sequences are u32 on Stellar; reject rather than wrap.
    let last_modified = u32::try_from(last_modified_u64)
        .map_err(|_| anyhow!("last_modified_ledger {last_modified_u64} does not fit u32"))?;
    let balances = v["balances"]
        .as_array()
        .ok_or_else(|| anyhow!("no balances for {account}"))?;
    let mut out: Vec<(String, u64)> = Vec::new();
    for b in balances {
        let Some(id) = asset_id(b) else { continue };
        if let Some(s) = b["balance"].as_str() {
            let amt = xlm_to_stroops(s)?;
            out.push((id, amt));
        }
    }
    Ok((out, last_modified))
}

/// A live reserve read: the native total in stroops, the ledger sequence it was
/// bound at, the per-account NATIVE breakdown `(account, stroops,
/// last_modified_ledger)`, and the per-asset aggregate across all accounts
/// `(asset_id, amount)` — every asset the reserve accounts hold, native first.
///
/// `total` counts NATIVE (XLM) only — the asset customer liabilities are
/// denominated in — so single-asset coverage stays exact. `per_asset` discloses
/// every other asset held so the reserve picture is complete and auditable; a
/// price source (e.g. Reflector) can later value those into the liability unit.
pub struct ReserveRead {
    pub total: u64,
    pub sequence: u32,
    pub per_account: Vec<(String, u64, u32)>,
    pub per_asset: Vec<(String, u64)>,
}

/// Read the reserve account list (one `G...` per line, `#` comments) and sum the
/// live native balances, binding `R` to a fixed ledger sequence.
///
/// The ledger sequence is pinned FIRST, then each account is read, and any account
/// whose `last_modified_ledger` is after the pinned sequence is rejected. This
/// makes `sequence` a true consistent snapshot point: every summed balance is the
/// account's state at or before `sequence`, with none modified afterwards. (Reading
/// the sequence *after* the balances would admit a window where an account moves
/// mid-read yet still satisfies `last_modified <= sequence`, binding a
/// snapshot-inconsistent `R`.) An auditor re-reading the same accounts gets the
/// same `R` as long as their `last_modified_ledger` is unchanged. `R` is never an
/// asserted figure.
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
    // Pin the snapshot point before reading any balance (ledgers are monotonic, so
    // anything modified during the read closes in a ledger > sequence and is caught
    // below).
    let sequence = latest_ledger_sequence()?;
    let mut per_account = Vec::new();
    let mut asset_totals: Vec<(String, u64)> = Vec::new();
    let mut total = 0u64;
    for a in accounts {
        let (balances, modified) = account_balances(&a)?;
        if modified > sequence {
            bail!(
                "reserve account {a} was modified at ledger {modified}, after the pinned \
                 sequence {sequence}; re-read the reserves to bind a consistent R"
            );
        }
        let mut native = 0u64;
        for (id, amt) in &balances {
            // Aggregate per asset across all accounts.
            if let Some(entry) = asset_totals.iter_mut().find(|(k, _)| k == id) {
                entry.1 = entry
                    .1
                    .checked_add(*amt)
                    .ok_or_else(|| anyhow!("reserve overflow for asset {id}"))?;
            } else {
                asset_totals.push((id.clone(), *amt));
            }
            if id == "native" {
                native = native
                    .checked_add(*amt)
                    .ok_or_else(|| anyhow!("native reserve overflow for {a}"))?;
            }
        }
        total = total
            .checked_add(native)
            .ok_or_else(|| anyhow!("reserve total overflow"))?;
        per_account.push((a, native, modified));
    }
    // Native first, then issued assets in stable (read) order.
    asset_totals.sort_by_key(|(k, _)| *k != "native");
    Ok(ReserveRead {
        total,
        sequence,
        per_account,
        per_asset: asset_totals,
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

    #[test]
    fn asset_id_native() {
        let b = serde_json::json!({ "asset_type": "native", "balance": "10.0" });
        assert_eq!(asset_id(&b).as_deref(), Some("native"));
    }

    #[test]
    fn asset_id_credit_is_code_colon_issuer() {
        let b = serde_json::json!({
            "asset_type": "credit_alphanum4",
            "asset_code": "USDC",
            "asset_issuer": "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN",
            "balance": "1.0"
        });
        assert_eq!(
            asset_id(&b).as_deref(),
            Some("USDC:GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN")
        );
        let b12 = serde_json::json!({
            "asset_type": "credit_alphanum12",
            "asset_code": "LONGASSET",
            "asset_issuer": "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN",
            "balance": "1.0"
        });
        assert!(asset_id(&b12).unwrap().starts_with("LONGASSET:"));
    }

    #[test]
    fn asset_id_skips_unknown_types() {
        // Liquidity-pool shares (and any future type) must not be miscounted.
        let b = serde_json::json!({ "asset_type": "liquidity_pool_shares", "balance": "1.0" });
        assert_eq!(asset_id(&b), None);
    }
}
