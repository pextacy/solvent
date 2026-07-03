//! Authoritative on-chain reads of the Solvent contract via the `stellar` CLI.
//!
//! The contract is the source of truth. These functions simulate read-only
//! invocations (`--send=no`) and parse the JSON the CLI prints. This mirrors how
//! the host crate integrates with Stellar, so the backend trusts exactly the same
//! path the rest of the project already verifies on testnet.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use tokio::process::Command;

use super::StellarConfig;

/// Hard wall-clock cap on a single `stellar` CLI invocation. The public on-chain
/// routes have only `MAX_CONCURRENT_ONCHAIN` slots; without a timeout a stalled
/// RPC would pin a slot indefinitely and starve every other caller. On elapse the
/// child is killed (via `kill_on_drop`) and the call surfaces as an upstream error.
const CLI_TIMEOUT: Duration = Duration::from_secs(45);

/// An attestation as read from the contract.
#[derive(Debug, Clone)]
pub struct OnchainAttestation {
    pub result: bool,
    pub timestamp: i64,
    pub root: String, // 64-char hex
    pub prover: String,
    pub reserve_sequence: i64,
}

/// The contract's pinned configuration and counters — what makes an attestation
/// trustworthy: the verifier and guest image id are PINNED at construction, so
/// only a real proof from this exact program, checked by this exact verifier, can
/// be stored. All real on-chain reads.
#[derive(Debug, Clone)]
pub struct OnchainContractInfo {
    pub admin: String,
    pub verifier: String,
    pub image_id: String, // 64-char hex (pinned guest image id)
    pub paused: bool,
    pub version: i64,
    pub count: i64,
}

/// Run `stellar contract invoke ... -- <args>` read-only and return stdout.
async fn invoke_read(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
    call_args: &[&str],
) -> Result<String> {
    let mut cmd = Command::new(&cfg.cli);
    cmd.arg("contract")
        .arg("invoke")
        .arg("--network")
        .arg(&cfg.network)
        .arg("--source-account")
        .arg(source)
        .arg("--send")
        .arg("no")
        .arg("--id")
        .arg(contract_id)
        .arg("--");
    cmd.args(call_args);
    // Ensure the child is reaped if the timeout fires (or the future is dropped).
    cmd.kill_on_drop(true);

    let output = tokio::time::timeout(CLI_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            anyhow!(
                "{} contract invoke timed out after {}s",
                cfg.cli,
                CLI_TIMEOUT.as_secs()
            )
        })?
        .with_context(|| format!("running {} contract invoke", cfg.cli))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        bail!("stellar invoke failed: {stderr}");
    }
    Ok(stdout)
}

/// `count()` — number of attestations written (the next id).
pub async fn attestation_count(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
) -> Result<i64> {
    let out = invoke_read(cfg, source, contract_id, &["count"]).await?;
    parse_int(&out).ok_or_else(|| anyhow!("count() returned unparseable output: {out}"))
}

/// `latest()` — the most recent attestation, or `None` (CLI prints `null`).
pub async fn latest_attestation(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
) -> Result<Option<OnchainAttestation>> {
    let out = invoke_read(cfg, source, contract_id, &["latest"]).await?;
    parse_attestation(&out)
}

/// `attestation(id)` — a specific attestation, or `None`.
pub async fn attestation_by_id(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
    id: i64,
) -> Result<Option<OnchainAttestation>> {
    let id_s = id.to_string();
    let out = invoke_read(cfg, source, contract_id, &["attestation", "--id", &id_s]).await?;
    parse_attestation(&out)
}

/// `check_inclusion(id, balance, path)` — authoritative on-chain verdict. `path`
/// is the JSON array shape the CLI accepts for `Vec<InclusionStep>`.
pub async fn check_inclusion(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
    id: u64,
    balance: u64,
    path_json: &str,
) -> Result<bool> {
    let id_s = id.to_string();
    let bal_s = balance.to_string();
    let out = invoke_read(
        cfg,
        source,
        contract_id,
        &[
            "check_inclusion",
            "--id",
            &id_s,
            "--balance",
            &bal_s,
            "--path",
            path_json,
        ],
    )
    .await?;
    match out.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => bail!("check_inclusion returned unexpected output: {other}"),
    }
}

/// `config()` + `version()` + `count()` — the contract's pinned config and
/// counters, all read-only. The verifier and image id are pinned at construction.
pub async fn contract_info(
    cfg: &StellarConfig,
    source: &str,
    contract_id: &str,
) -> Result<OnchainContractInfo> {
    let cfg_out = invoke_read(cfg, source, contract_id, &["config"]).await?;
    let v: serde_json::Value = serde_json::from_str(cfg_out.trim())
        .with_context(|| format!("parsing config() JSON: {cfg_out}"))?;
    let admin = v["admin"]
        .as_str()
        .ok_or_else(|| anyhow!("config missing `admin`"))?
        .to_string();
    let verifier = v["verifier"]
        .as_str()
        .ok_or_else(|| anyhow!("config missing `verifier`"))?
        .to_string();
    let image_id = v["image_id"]
        .as_str()
        .ok_or_else(|| anyhow!("config missing `image_id`"))?
        .to_string();
    let paused = v["paused"]
        .as_bool()
        .ok_or_else(|| anyhow!("config missing `paused`"))?;

    let version = parse_int(&invoke_read(cfg, source, contract_id, &["version"]).await?)
        .ok_or_else(|| anyhow!("version() returned unparseable output"))?;
    let count = attestation_count(cfg, source, contract_id).await?;

    Ok(OnchainContractInfo {
        admin,
        verifier,
        image_id,
        paused,
        version,
        count,
    })
}

/// Parse a possibly-quoted integer the CLI may print as `7` or `"7"`.
fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim().trim_matches('"');
    t.parse::<i64>().ok()
}

/// Parse the CLI's JSON for `Option<Attestation>`. `null` => `None`.
fn parse_attestation(out: &str) -> Result<Option<OnchainAttestation>> {
    let trimmed = out.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(None);
    }
    let v: serde_json::Value = serde_json::from_str(trimmed)
        .with_context(|| format!("parsing attestation JSON: {trimmed}"))?;
    if v.is_null() {
        return Ok(None);
    }

    let result = v["result"]
        .as_bool()
        .ok_or_else(|| anyhow!("missing `result`"))?;
    let timestamp = json_int(&v["timestamp"]).ok_or_else(|| anyhow!("missing `timestamp`"))?;
    let reserve_sequence =
        json_int(&v["reserve_sequence"]).ok_or_else(|| anyhow!("missing `reserve_sequence`"))?;
    let root = v["root"]
        .as_str()
        .ok_or_else(|| anyhow!("missing `root`"))?
        .to_string();
    let prover = v["prover"]
        .as_str()
        .ok_or_else(|| anyhow!("missing `prover`"))?
        .to_string();

    Ok(Some(OnchainAttestation {
        result,
        timestamp,
        root,
        prover,
        reserve_sequence,
    }))
}

/// Accept an integer that may be encoded as a JSON number or a JSON string.
fn json_int(v: &serde_json::Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    if let Some(u) = v.as_u64() {
        return Some(u as i64);
    }
    v.as_str().and_then(|s| s.parse::<i64>().ok())
}
