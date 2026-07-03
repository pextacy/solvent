//! Live reserve reads from Stellar Horizon.
//!
//! The reserve total `R` is read from real Stellar accounts at a fixed ledger
//! sequence. The sequence travels with the snapshot so anyone can re-read the same
//! accounts and reproduce `R`. This is the async port of the host's `reserves.rs`;
//! it must never assert a figure.

use anyhow::{anyhow, Context, Result};
use reqwest::Client;

/// A live reserve read: native total in stroops, the ledger sequence it was read
/// at, the per-account NATIVE breakdown, and the per-asset aggregate across all
/// accounts `(asset_id, amount)`.
///
/// `total_stroops` counts NATIVE (XLM) only — the asset liabilities are
/// denominated in — so single-asset coverage stays exact. `per_asset` discloses
/// every other asset the reserve accounts hold for a complete, auditable picture.
pub struct ReserveRead {
    pub total_stroops: u64,
    pub sequence: u32,
    pub per_account: Vec<(String, u64)>,
    pub per_asset: Vec<(String, u64)>,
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
    // would understate the reserve figure. Mirrors the proof-critical host reader
    // (`host/src/reserves.rs`) so the displayed/monitored R cannot diverge from the
    // bound R on a malformed Horizon amount.
    let frac: u64 = frac
        .parse()
        .with_context(|| format!("fraction part of {s}"))?;
    whole
        .checked_mul(10_000_000)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| anyhow!("stroop overflow for {s}"))
}

/// Upper bound on a Horizon response body we will buffer. Account and ledger JSON
/// from Horizon is a few KiB; 8 MiB is generous headroom while still refusing an
/// upstream (or MITM) that streams an unbounded body to exhaust memory.
const MAX_HORIZON_BODY: u64 = 8 * 1024 * 1024;

async fn get_json(http: &Client, url: &str) -> Result<serde_json::Value> {
    let mut resp = http
        .get(url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?;
    let status = resp.status();

    // Reject early if the upstream declares an oversized body.
    if let Some(len) = resp.content_length() {
        if len > MAX_HORIZON_BODY {
            return Err(anyhow!("GET {url} -> body too large ({len} bytes)"));
        }
    }

    // Accumulate chunks with a hard ceiling so a missing/lying Content-Length
    // cannot stream us out of memory.
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .with_context(|| format!("reading body of {url}"))?
    {
        if body.len() as u64 + chunk.len() as u64 > MAX_HORIZON_BODY {
            return Err(anyhow!(
                "GET {url} -> body exceeded {MAX_HORIZON_BODY} bytes"
            ));
        }
        body.extend_from_slice(&chunk);
    }

    if !status.is_success() {
        let snippet = String::from_utf8_lossy(&body);
        return Err(anyhow!("GET {url} -> {status}: {snippet}"));
    }
    serde_json::from_slice(&body).with_context(|| format!("parsing JSON from {url}"))
}

/// The latest closed ledger sequence on the network — the fixed point reserves are
/// read at, recorded with the snapshot.
pub async fn latest_ledger_sequence(http: &Client, horizon_url: &str) -> Result<u32> {
    let v = get_json(http, &format!("{horizon_url}/ledgers?order=desc&limit=1")).await?;
    v["_embedded"]["records"][0]["sequence"]
        .as_u64()
        .map(|s| s as u32)
        .ok_or_else(|| anyhow!("could not read latest ledger sequence"))
}

/// Canonical asset identifier for a Horizon balance entry: `"native"` for XLM or
/// `"CODE:ISSUER"` for an issued asset; `None` for non-spendable types (e.g.
/// liquidity-pool shares) so they are never miscounted as reserves.
pub fn asset_id(b: &serde_json::Value) -> Option<String> {
    match b["asset_type"].as_str()? {
        "native" => Some("native".to_string()),
        "credit_alphanum4" | "credit_alphanum12" => {
            let code = b["asset_code"].as_str()?;
            let issuer = b["asset_issuer"].as_str()?;
            Some(format!("{code}:{issuer}"))
        }
        _ => None,
    }
}

/// Validate a Stellar account strkey before it is interpolated into a URL path.
fn validate_account(account: &str) -> Result<()> {
    if account.len() != 56
        || !account
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Err(anyhow!("invalid reserve account format: {account}"));
    }
    Ok(())
}

/// All asset balances of an account `(asset_id, amount)` in smallest units.
pub async fn account_balances(
    http: &Client,
    horizon_url: &str,
    account: &str,
) -> Result<Vec<(String, u64)>> {
    validate_account(account)?;
    let v = get_json(http, &format!("{horizon_url}/accounts/{account}")).await?;
    let balances = v["balances"]
        .as_array()
        .ok_or_else(|| anyhow!("no balances for {account}"))?;
    let mut out = Vec::new();
    for b in balances {
        let Some(id) = asset_id(b) else { continue };
        if let Some(s) = b["balance"].as_str() {
            out.push((id, xlm_to_stroops(s)?));
        }
    }
    Ok(out)
}

/// Read live balances of `accounts` at the latest ledger sequence: the native
/// total (for coverage) plus a complete per-asset breakdown (for disclosure).
pub async fn read_reserves(
    http: &Client,
    horizon_url: &str,
    accounts: &[String],
) -> Result<ReserveRead> {
    if accounts.is_empty() {
        return Err(anyhow!("no reserve accounts configured"));
    }
    let sequence = latest_ledger_sequence(http, horizon_url).await?;
    let mut per_account = Vec::with_capacity(accounts.len());
    let mut asset_totals: Vec<(String, u64)> = Vec::new();
    let mut total = 0u64;
    for a in accounts {
        let balances = account_balances(http, horizon_url, a).await?;
        let mut native = 0u64;
        for (id, amt) in &balances {
            if let Some(entry) = asset_totals.iter_mut().find(|(k, _)| k == id) {
                entry.1 = entry.1.saturating_add(*amt);
            } else {
                asset_totals.push((id.clone(), *amt));
            }
            if id == "native" {
                native = native.saturating_add(*amt);
            }
        }
        total = total.saturating_add(native);
        per_account.push((a.clone(), native));
    }
    asset_totals.sort_by_key(|(k, _)| *k != "native");
    Ok(ReserveRead {
        total_stroops: total,
        sequence,
        per_account,
        per_asset: asset_totals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xlm_to_stroops_whole_and_fraction() {
        assert_eq!(xlm_to_stroops("10").unwrap(), 100_000_000);
        assert_eq!(xlm_to_stroops("1.5").unwrap(), 15_000_000);
        assert_eq!(xlm_to_stroops("0.0000001").unwrap(), 1);
        assert_eq!(xlm_to_stroops("0.5").unwrap(), 5_000_000);
    }

    #[test]
    fn xlm_to_stroops_long_fraction_truncates_to_seven_digits() {
        assert_eq!(xlm_to_stroops("1.123456789").unwrap(), 11_234_567);
    }

    #[test]
    fn xlm_to_stroops_rejects_malformed_input() {
        // A malformed fraction must error, not silently become 0 (which would
        // understate the reserve figure). Mirrors the host reader's contract.
        assert!(xlm_to_stroops("1.2x3").is_err());
        assert!(xlm_to_stroops("abc").is_err());
        // Overflow of the whole part must error, not wrap.
        assert!(xlm_to_stroops("18446744073709551616").is_err());
    }

    #[test]
    fn asset_id_native_and_credit() {
        let native = serde_json::json!({ "asset_type": "native", "balance": "10.0" });
        assert_eq!(asset_id(&native).as_deref(), Some("native"));
        let credit = serde_json::json!({
            "asset_type": "credit_alphanum4",
            "asset_code": "USDC",
            "asset_issuer": "GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN",
            "balance": "1.0"
        });
        assert_eq!(
            asset_id(&credit).as_deref(),
            Some("USDC:GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN")
        );
        // Non-spendable types are never miscounted as reserves.
        let pool = serde_json::json!({ "asset_type": "liquidity_pool_shares", "balance": "1.0" });
        assert_eq!(asset_id(&pool), None);
    }

    #[test]
    fn validate_account_rejects_bad_strkeys() {
        // 56-char upper/digit strkey accepted; wrong length or lowercase rejected.
        assert!(
            validate_account("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN").is_ok()
        );
        assert!(validate_account("TOO_SHORT").is_err());
        assert!(
            validate_account("ga5zsejyb37jrc5avcia5mop4rhtm335x2kgx3ihojapp5re34k4kzvn").is_err()
        );
    }
}
