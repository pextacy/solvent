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

/// Cap on a single captured stdout/stderr chunk stored in `proof_runs.logs`, so a
/// runaway/verbose host process cannot bloat memory or the row without bound.
const MAX_LOG_CHUNK: usize = 64 * 1024;

/// Outcome of one prover poll, used by the worker loop to pace itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// No queued run (or the claim itself failed) — idle.
    Idle,
    /// A run was claimed and completed successfully.
    Succeeded,
    /// A run was claimed but failed (or the claim query errored). The loop backs
    /// off so a persistently-failing run cannot hot-loop.
    Failed,
}

/// Reset proof runs orphaned in `running` past `timeout_secs` to `failed`.
/// Returns how many were reaped. Thin wrapper over the DB helper.
pub async fn reap_orphans(state: &AppState, timeout_secs: i64) -> anyhow::Result<u64> {
    Ok(db::proof_runs::reap_stuck_running(state.db(), timeout_secs).await?)
}

/// Claim and execute one queued run, if any, reporting the outcome.
pub async fn run_once(state: &AppState) -> RunOutcome {
    let run = match db::proof_runs::claim_next(state.db()).await {
        Ok(Some(r)) => r,
        Ok(None) => return RunOutcome::Idle,
        Err(e) => {
            tracing::error!(error = %e, "prover: failed to claim run");
            // A DB error here should back off, not spin.
            return RunOutcome::Failed;
        }
    };

    tracing::info!(run = %run.id, "prover: starting run");
    if let Err(e) = execute(state, &run).await {
        let msg = e.to_string();
        tracing::warn!(run = %run.id, error = %msg, "prover: run failed");
        let _ = db::proof_runs::mark_failed(state.db(), run.id, &msg).await;
        RunOutcome::Failed
    } else {
        RunOutcome::Succeeded
    }
}

async fn execute(state: &AppState, run: &ProofRun) -> anyhow::Result<()> {
    let custodian = db::custodians::find_by_id(state.db(), run.custodian_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("custodian not found"))?;

    let prover_account = custodian
        .prover_account
        .clone()
        .ok_or_else(|| anyhow::anyhow!("custodian has no prover_account configured"))?;
    let stellar_source = custodian.stellar_source.clone().ok_or_else(|| {
        anyhow::anyhow!("custodian has no stellar_source (CLI identity) configured")
    })?;

    // Stage inputs into a per-run work directory.
    let work_dir = PathBuf::from(&state.config().prover.work_dir).join(run.id.to_string());
    tokio::fs::create_dir_all(&work_dir).await?;

    // The work dir stages the customer ledger CSV and the reserve list — both
    // sensitive. Always remove it when the run finishes, however it exits (timeout,
    // non-zero status, or any `?` error), not only on the success path.
    let result = staged_run(
        state,
        run,
        &custodian,
        &prover_account,
        &stellar_source,
        &work_dir,
    )
    .await;
    if let Err(e) = clean_workdir(&work_dir).await {
        tracing::warn!(run = %run.id, error = %e, "prover: failed to clean work dir");
    }
    result
}

/// The body of a run with its work dir already staged. Split out from
/// [`execute`] so the caller can clean the work dir on every exit path.
async fn staged_run(
    state: &AppState,
    run: &ProofRun,
    custodian: &crate::domain::models::Custodian,
    prover_account: &str,
    stellar_source: &str,
    work_dir: &std::path::Path,
) -> anyhow::Result<()> {
    let ledger_csv = write_ledger_csv(state, run.ledger_id, work_dir).await?;
    let reserves_file = write_reserves_file(state, custodian.id, work_dir).await?;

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
        .arg(work_dir)
        .env("APP_ID", &custodian.contract_id)
        .env("PROVER", prover_account)
        .env("STELLAR_SOURCE", stellar_source)
        .env("STELLAR_NETWORK", &custodian.network);
    // Forward the RISC Zero prover selection so an operator can drive a remote/GPU
    // prover (e.g. RISC0_PROVER=bonsai with BONSAI_API_KEY/BONSAI_API_URL) for a
    // real large-scale proof without any code change — see docs/roadmap.md R3.
    // The child already inherits the backend's environment; forwarding these
    // explicitly keeps remote proving operable even if the inherited environment is
    // ever cleared, and documents the contract between backend and host.
    for key in [
        "RISC0_PROVER",
        "BONSAI_API_KEY",
        "BONSAI_API_URL",
        "RISC0_DEV_MODE",
    ] {
        if let Ok(val) = std::env::var(key) {
            cmd.env(key, val);
        }
    }
    // Reap the child if the timeout fires or this future is dropped.
    cmd.kill_on_drop(true);

    // Per-run wall-clock cap (configurable via PROVER_TIMEOUT_SECS). Without a cap a
    // wedged child holds its work-dir and a worker slot indefinitely; generous so a
    // real proof never trips it. The DB-level orphan reaper is the backstop for the
    // run row (its threshold is derived from this same value); this kills the process.
    let prover_timeout = state.config().prover.timeout;
    let output = tokio::time::timeout(prover_timeout, cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("host submit timed out after {}s", prover_timeout.as_secs()))?
        .map_err(|e| anyhow::anyhow!("failed to launch host binary {host_bin}: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    // Cap stored log volume: keep the tail (where errors and the final summary
    // live) so a verbose host run cannot bloat the row or memory. Parsing below
    // still uses the full stdout.
    db::proof_runs::append_logs(state.db(), run.id, &tail(&stdout, MAX_LOG_CHUNK)).await?;
    if !stderr.trim().is_empty() {
        db::proof_runs::append_logs(
            state.db(),
            run.id,
            &format!("\n[stderr]\n{}", tail(&stderr, MAX_LOG_CHUNK)),
        )
        .await?;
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
    // next indexer pass. Best-effort, and ONLY when the host reported every field we
    // would store: we never fabricate a solvency verdict (or timestamp/sequence)
    // from a parse miss. The upsert is `ON CONFLICT DO NOTHING`, so a wrong row here
    // would become permanent; if anything is missing we skip and let the
    // chain-authoritative indexer fill the row from the contract.
    if let (Some(id), Some(root), Some(solvent), Some(timestamp), Some(reserve_sequence)) = (
        parsed.attestation_id,
        parsed.root,
        parsed.solvent,
        parsed.timestamp,
        parsed.reserve_sequence,
    ) {
        let ledger_id = db::ledgers::find_by_root(state.db(), custodian.id, &root)
            .await?
            .map(|l| l.id);
        let _ = db::attestations::upsert(
            state.db(),
            custodian.id,
            db::attestations::MirrorRow {
                onchain_id: id,
                result: solvent,
                timestamp,
                root,
                prover: prover_account.to_string(),
                reserve_sequence,
                ledger_id,
            },
        )
        .await;
    }

    tracing::info!(run = %run.id, "prover: run succeeded");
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
        // Escape the customer_id so a comma or newline in it cannot shift columns
        // or inject rows — that would silently corrupt the leaf<->balance mapping
        // the guest/contract prove over.
        csv.push_str(&csv_field(&e.customer_id));
        csv.push(',');
        csv.push_str(&e.balance.to_string());
        csv.push('\n');
    }
    let path = work_dir.join("ledger.csv");
    tokio::fs::write(&path, csv).await?;
    Ok(path)
}

/// RFC-4180 CSV field quoting: wrap a field in double quotes (doubling any
/// embedded quote) whenever it contains a comma, quote, CR, or LF; otherwise
/// emit it verbatim. Guarantees one field never bleeds into the next.
fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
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

/// Return at most the last `n` BYTES of `s`, but never split a UTF-8 codepoint —
/// slicing a `&str` mid-codepoint panics. We walk forward from the naive cut
/// point to the next char boundary, so the result is valid UTF-8 (and at most
/// `n` bytes long).
fn tail(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.len() <= n {
        return s.to_string();
    }
    let mut start = s.len() - n;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    s[start..].to_string()
}
