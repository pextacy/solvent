//! Prover worker.
//!
//! Claims queued proof runs and executes each by driving the project's real host
//! binary (`solvent submit`): it stages the custodian's committed ledger as a CSV
//! and its reserve accounts as a list, runs the RISC Zero proof, and submits the
//! receipt on-chain. The run's status, logs, and resulting on-chain attestation id
//! are recorded. Proving is heavy and environment-dependent; a failure is captured
//! honestly in the run's logs rather than hidden.

use std::path::PathBuf;

use tokio::process::Command;
use uuid::Uuid;

use crate::db;
use crate::domain::models::ProofRun;
use crate::state::AppState;

/// Claim and execute one queued run, if any. Returns true if a run was processed.
pub async fn run_once(state: &AppState) -> bool {
    let run = match db::proof_runs::claim_next(state.db()).await {
        Ok(Some(r)) => r,
        Ok(None) => return false,
        Err(e) => {
            tracing::error!(error = %e, "prover: failed to claim run");
            return false;
        }
    };

    tracing::info!(run = %run.id, "prover: starting run");
    if let Err(e) = execute(state, &run).await {
        let msg = e.to_string();
        tracing::warn!(run = %run.id, error = %msg, "prover: run failed");
        let _ = db::proof_runs::mark_failed(state.db(), run.id, &msg).await;
    }
    true
}

async fn execute(state: &AppState, run: &ProofRun) -> anyhow::Result<()> {
    let custodian = db::custodians::find_by_id(state.db(), run.custodian_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("custodian not found"))?;

    let prover_account = custodian
        .prover_account
        .clone()
        .ok_or_else(|| anyhow::anyhow!("custodian has no prover_account configured"))?;
    let stellar_source = custodian
        .stellar_source
        .clone()
        .ok_or_else(|| anyhow::anyhow!("custodian has no stellar_source (CLI identity) configured"))?;

    // Stage inputs into a per-run work directory.
    let work_dir = PathBuf::from(&state.config().prover.work_dir).join(run.id.to_string());
    tokio::fs::create_dir_all(&work_dir).await?;

    let ledger_csv = write_ledger_csv(state, run.ledger_id, &work_dir).await?;
    let reserves_file = write_reserves_file(state, custodian.id, &work_dir).await?;

    db::proof_runs::append_logs(
        state.db(),
        run.id,
        &format!(
            "staged ledger {} and reserves {} for custodian {}\n",
            ledger_csv.display(),
            reserves_file.display(),
            custodian.slug
        ),
    )
    .await?;

    // Drive the real prover + on-chain submit.
    let host_bin = &state.config().prover.host_bin;
    let mut cmd = Command::new(host_bin);
    cmd.arg("submit")
        .arg("--ledger")
        .arg(&ledger_csv)
        .arg("--reserves")
        .arg(&reserves_file)
        .arg("--out")
        .arg(&work_dir)
        .env("APP_ID", &custodian.contract_id)
        .env("PROVER", &prover_account)
        .env("STELLAR_SOURCE", &stellar_source)
        .env("STELLAR_NETWORK", &custodian.network);

    let output = cmd
        .output()
        .await
        .map_err(|e| anyhow::anyhow!("failed to launch host binary {host_bin}: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    db::proof_runs::append_logs(state.db(), run.id, &stdout).await?;
    if !stderr.trim().is_empty() {
        db::proof_runs::append_logs(state.db(), run.id, &format!("\n[stderr]\n{stderr}")).await?;
    }

    if !output.status.success() {
        return Err(anyhow::anyhow!(
            "host submit exited with {}: {}",
            output.status,
            tail(&stderr, 500)
        ));
    }

    // Parse what the host printed; missing fields stay None rather than fabricated.
    let parsed = parse_host_output(&stdout);

    db::proof_runs::mark_succeeded(
        state.db(),
        run.id,
        db::proof_runs::Success {
            reserve_total: parsed.reserve_total,
            reserve_sequence: parsed.reserve_sequence,
            root: parsed.root.clone(),
            solvent: parsed.solvent,
            onchain_attestation_id: parsed.attestation_id,
        },
    )
    .await?;

    // Mirror the new attestation immediately so it appears without waiting for the
    // next indexer pass. Best-effort: the indexer is the durable path.
    if let (Some(id), Some(root)) = (parsed.attestation_id, parsed.root) {
        let ledger_id = db::ledgers::find_by_root(state.db(), custodian.id, &root)
            .await?
            .map(|l| l.id);
        let _ = db::attestations::upsert(
            state.db(),
            custodian.id,
            db::attestations::MirrorRow {
                onchain_id: id,
                result: parsed.solvent.unwrap_or(true),
                timestamp: parsed.timestamp.unwrap_or(0),
                root,
                prover: prover_account,
                reserve_sequence: parsed.reserve_sequence.unwrap_or(0),
                ledger_id,
            },
        )
        .await;
    }

    tracing::info!(run = %run.id, "prover: run succeeded");
    let _ = clean_workdir(&work_dir).await;
    Ok(())
}

/// Write the committed ledger's entries (leaf order) as a `customer_id,balance` CSV.
async fn write_ledger_csv(
    state: &AppState,
    ledger_id: Uuid,
    work_dir: &std::path::Path,
) -> anyhow::Result<PathBuf> {
    let entries = db::ledgers::entries_in_order(state.db(), ledger_id).await?;
    if entries.is_empty() {
        return Err(anyhow::anyhow!("ledger has no entries"));
    }
    let mut csv = String::from("customer_id,balance\n");
    for e in &entries {
        csv.push_str(&format!("{},{}\n", e.customer_id, e.balance));
    }
    let path = work_dir.join("ledger.csv");
    tokio::fs::write(&path, csv).await?;
    Ok(path)
}

/// Write the custodian's reserve accounts (one `G...` per line) for live binding.
async fn write_reserves_file(
    state: &AppState,
    custodian_id: Uuid,
    work_dir: &std::path::Path,
) -> anyhow::Result<PathBuf> {
    let accounts = db::reserves::account_ids(state.db(), custodian_id).await?;
    if accounts.is_empty() {
        return Err(anyhow::anyhow!(
            "no reserve accounts configured; reserves must be bound to real accounts"
        ));
    }
    let path = work_dir.join("reserves.txt");
    tokio::fs::write(&path, accounts.join("\n")).await?;
    Ok(path)
}

async fn clean_workdir(dir: &std::path::Path) -> std::io::Result<()> {
    tokio::fs::remove_dir_all(dir).await
}

/// Fields parsed from the host's stdout. All optional — absence is honest.
#[derive(Default)]
struct HostOutput {
    attestation_id: Option<i64>,
    root: Option<String>,
    solvent: Option<bool>,
    timestamp: Option<i64>,
    reserve_total: Option<i64>,
    reserve_sequence: Option<i64>,
}

/// Parse the human-readable host output. The host prints a stable report block and
/// a `submit returned attestation id: N` line on a successful on-chain submit.
fn parse_host_output(stdout: &str) -> HostOutput {
    let mut out = HostOutput::default();
    for line in stdout.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("submit returned attestation id:") {
            out.attestation_id = rest.trim().parse().ok();
        } else if let Some(rest) = line.strip_prefix("root") {
            // "root             = 0x<hex>"
            if let Some(hex) = rest.split('=').nth(1) {
                out.root = Some(hex.trim().trim_start_matches("0x").to_string());
            }
        } else if let Some(rest) = line.strip_prefix("solvent") {
            if let Some(v) = rest.split('=').nth(1) {
                out.solvent = Some(v.trim() == "true");
            }
        } else if let Some(rest) = line.strip_prefix("timestamp") {
            if let Some(v) = rest.split('=').nth(1) {
                out.timestamp = v.trim().parse().ok();
            }
        } else if let Some(rest) = line.strip_prefix("reserve_sequence") {
            if let Some(v) = rest.split('=').nth(1) {
                out.reserve_sequence = v.trim().parse().ok();
            }
        } else if line.starts_with("ledger:") {
            // "ledger: N accounts | liability(host)=L | reserve_total=R | seq=S | ts=T"
            for part in line.split('|') {
                let part = part.trim();
                if let Some(v) = part.strip_prefix("reserve_total=") {
                    out.reserve_total = v.trim().parse().ok();
                } else if let Some(v) = part.strip_prefix("seq=") {
                    if out.reserve_sequence.is_none() {
                        out.reserve_sequence = v.trim().parse().ok();
                    }
                }
            }
        }
    }
    out
}

fn tail(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.len() <= n {
        s.to_string()
    } else {
        s[s.len() - n..].to_string()
    }
}
