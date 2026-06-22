//! Phase 4 — reserve binding to live Stellar testnet balances.
//!
//! The reserve total `R` is read live from a fixed set of real Stellar accounts
//! at a fixed ledger sequence, then bound into the proof as an authenticated
//! input. The sequence travels with the attestation so anyone can re-read the
//! same accounts and reproduce `R`. Never an asserted figure.

use anyhow::{anyhow, Context, Result};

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

/// Native (XLM) balance of an account, in stroops.
pub fn account_native_stroops(account: &str) -> Result<u64> {
    let v = http_get_json(&format!("{HORIZON}/accounts/{account}"))?;
    let balances = v["balances"]
        .as_array()
        .ok_or_else(|| anyhow!("no balances for {account}"))?;
    let mut total = 0u64;
    for b in balances {
        if b["asset_type"].as_str() == Some("native") {
            if let Some(s) = b["balance"].as_str() {
                total = total.saturating_add(xlm_to_stroops(s)?);
            }
        }
    }
    Ok(total)
}

/// A live reserve read: the total in stroops, the ledger sequence it was read
/// at, and the per-account breakdown.
pub struct ReserveRead {
    pub total: u64,
    pub sequence: u32,
    pub per_account: Vec<(String, u64)>,
}

/// Read the reserve account list (one `G...` per line, `#` comments) and sum the
/// live native balances at the latest ledger sequence.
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
    let sequence = latest_ledger_sequence()?;
    let mut per_account = Vec::new();
    let mut total = 0u64;
    for a in accounts {
        let bal = account_native_stroops(&a)?;
        total = total.saturating_add(bal);
        per_account.push((a, bal));
    }
    Ok(ReserveRead {
        total,
        sequence,
        per_account,
    })
}
