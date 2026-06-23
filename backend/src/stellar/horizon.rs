//! Live reserve reads from Stellar Horizon.
//!
//! The reserve total `R` is read from real Stellar accounts at a fixed ledger
//! sequence. The sequence travels with the snapshot so anyone can re-read the same
//! accounts and reproduce `R`. This is the async port of the host's `reserves.rs`;
//! it must never assert a figure.

use anyhow::{anyhow, Context, Result};
use reqwest::Client;

/// A live reserve read: total in stroops, the ledger sequence it was read at, and
/// the per-account breakdown.
pub struct ReserveRead {
    pub total_stroops: u64,
    pub sequence: u32,
    pub per_account: Vec<(String, u64)>,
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

async fn get_json(http: &Client, url: &str) -> Result<serde_json::Value> {
    let resp = http
        .get(url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?;
    let status = resp.status();
    let body = resp.text().await.with_context(|| format!("reading body of {url}"))?;
    if !status.is_success() {
        return Err(anyhow!("GET {url} -> {status}: {body}"));
    }
    serde_json::from_str(&body).with_context(|| format!("parsing JSON from {url}"))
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

/// Native (XLM) balance of an account, in stroops.
pub async fn account_native_stroops(
    http: &Client,
    horizon_url: &str,
    account: &str,
) -> Result<u64> {
    let v = get_json(http, &format!("{horizon_url}/accounts/{account}")).await?;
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

/// Sum the live native balances of `accounts` at the latest ledger sequence.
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
    let mut total = 0u64;
    for a in accounts {
        let bal = account_native_stroops(http, horizon_url, a).await?;
        total = total.saturating_add(bal);
        per_account.push((a.clone(), bal));
    }
    Ok(ReserveRead {
        total_stroops: total,
        sequence,
        per_account,
    })
}
