//! Solvent host driver.
//!
//! Assembles the guest input from a generated ledger, runs the RISC Zero prover
//! (or executor), decodes the public outputs, and — for `submit` — wraps the
//! proof to Groth16 and drives the on-chain attestation.
//!
//! Usage:
//!   solvent exec     --ledger <csv> [--margin N] [--seq N] [--ts N]
//!   solvent prove    --ledger <csv> [--margin N] [--seq N] [--ts N] [--groth16]
//!   solvent submit   --ledger <csv> --reserves <file> [--ts N] [--out DIR]
//!   solvent reserves --reserves <file>
//!   solvent export   --ledger <csv> [--out web/db/seed.sql]
//!   solvent image-id
//!
//! `exec` runs the guest in the executor (fast, no proof) and prints the cycle
//! count and journal. `prove` produces and verifies a real receipt (STARK, or a
//! Groth16-wrapped receipt with `--groth16`). `submit` proves to Groth16, writes
//! the on-chain artifacts (seal / image_id / public outputs), then — when the
//! deployment env is set — calls the contract's `submit` and confirms `latest()`.
//! `export` builds the Merkle-sum tree and emits the SQL the web app's Neon
//! database serves inclusion paths from (Phase 5).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{anyhow, bail, Context, Result};
use risc0_zkvm::sha::Digest;
use risc0_zkvm::{default_executor, default_prover, ExecutorEnv, ProverOpts, Receipt};
use solvent_crypto::{build_levels, build_root, GuestInput, LedgerEntry, Poseidon2, PublicOutputs};
use solvent_methods::{SOLVENT_GUEST_ELF, SOLVENT_GUEST_ID};

mod reserves;

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn arg_u64(args: &[String], key: &str) -> Option<u64> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn arg_str(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn has_flag(args: &[String], key: &str) -> bool {
    args.iter().any(|a| a == key)
}

/// Parse a `customer_id,balance` CSV (with header) into ledger entries. The id
/// is the 0-based row index; the balance column is parsed as a signed integer so
/// an injected negative balance reaches the guest's non-negative constraint.
fn read_ledger(path: &str) -> Result<Vec<LedgerEntry>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        // Skip blanks and the single header row. Match the header EXACTLY, not by
        // prefix: a real customer_id such as `customer_id_007` would otherwise be
        // mistaken for a header and silently dropped, shifting every later leaf
        // index and understating the proven liability (host root != committed root).
        if line.is_empty() || line == "customer_id,balance" {
            continue;
        }
        // The balance is always the final, unquoted integer column. Read the LAST
        // comma-separated field (not the 2nd) so a customer_id that the prover
        // RFC-4180-quoted because it contains commas (e.g. `"acme,inc",100`) still
        // parses correctly. The id value itself is unused — the leaf id is the
        // data-row index below — so it is never parsed here.
        let col = line
            .rsplit(',')
            .next()
            .ok_or_else(|| anyhow!("malformed row: {line}"))?;
        let balance: i64 = col
            .trim()
            .parse()
            .with_context(|| format!("balance in: {line}"))?;
        // 0-based, contiguous id per *data* row (skips the header and blank
        // lines), so the leaf id matches the index Phase 5 uses to rebuild the
        // inclusion path. Must not be the raw file-line index.
        out.push(LedgerEntry {
            id: out.len() as u64,
            balance,
        });
    }
    if out.is_empty() {
        return Err(anyhow!("ledger is empty"));
    }
    Ok(out)
}

fn build_input(args: &[String]) -> Result<GuestInput> {
    let path = arg_str(args, "--ledger").ok_or_else(|| anyhow!("--ledger <csv> required"))?;
    let ledger = read_ledger(&path)?;
    let timestamp = arg_u64(args, "--ts").unwrap_or(0);
    let liability: i128 = ledger.iter().map(|e| e.balance as i128).sum();

    // Reserve binding. With `--reserves <file>` the PER-ACCOUNT balances are read
    // LIVE from Stellar testnet at a fixed ledger sequence (Phase 4) and bound into
    // the proof; the guest sums them in-circuit to derive R (so the host supplies
    // only the components, never the total). Otherwise fall back to a single
    // covering-margin synthetic account for local development.
    let (reserve_balances, reserve_sequence): (Vec<u64>, u32) =
        if let Some(rfile) = arg_str(args, "--reserves") {
            let r = reserves::read_reserves(&rfile)?;
            println!("live reserve read bound @ ledger sequence {}:", r.sequence);
            for (a, bal, modified) in &r.per_account {
                println!("  {a}  {bal} stroops (last modified @ ledger {modified})");
            }
            let balances = r.per_account.iter().map(|(_, bal, _)| *bal).collect();
            (balances, r.sequence)
        } else {
            let margin = arg_u64(args, "--margin").unwrap_or(0);
            // `--seq` is a u32 ledger sequence; reject an out-of-range value rather
            // than wrapping it into a different (wrong) bound sequence.
            let seq_u64 = arg_u64(args, "--seq").unwrap_or(0);
            let seq = u32::try_from(seq_u64)
                .map_err(|_| anyhow!("--seq {seq_u64} does not fit a u32 ledger sequence"))?;
            // Clamp negatives to 0, then convert checked so a liability beyond u64
            // errors clearly instead of silently wrapping into a bogus reserve total.
            let liability_u64 = u64::try_from(liability.max(0))
                .map_err(|_| anyhow!("liability {liability} exceeds u64 reserve total"))?;
            (vec![liability_u64.saturating_add(margin)], seq)
        };

    // Host-side total for display and for the backend prover worker, which parses
    // the `reserve_total=` field of this line. The guest re-derives R from
    // `reserve_balances` independently; this number is informational, not trusted.
    let reserve_total: u128 = reserve_balances.iter().map(|b| *b as u128).sum();

    println!(
        "ledger: {} accounts | liability(host)={} | reserve_total={} | seq={} | ts={}",
        ledger.len(),
        liability,
        reserve_total,
        reserve_sequence,
        timestamp
    );

    Ok(GuestInput {
        ledger,
        reserve_balances,
        reserve_sequence,
        timestamp,
    })
}

fn report(out: &PublicOutputs) {
    println!("public outputs (journal):");
    println!("  root             = 0x{}", hex(&out.root));
    println!("  solvent          = {}", out.solvent);
    println!("  timestamp        = {}", out.timestamp);
    println!("  reserve_sequence = {}", out.reserve_sequence);
}

fn cmd_exec(args: &[String]) -> Result<()> {
    let input = build_input(args)?;

    // Host-side root for a cross-check against the guest's committed root.
    let pos = Poseidon2::new();
    let leaves: Vec<(u64, u64)> = input
        .ledger
        .iter()
        .map(|e| (e.id, e.balance.max(0) as u64))
        .collect();
    let (host_root, host_l) = build_root(&pos, &leaves);

    let env = ExecutorEnv::builder().write(&input)?.build()?;
    let t0 = Instant::now();
    let session = default_executor().execute(env, SOLVENT_GUEST_ELF)?;
    let dt = t0.elapsed();

    let out = PublicOutputs::from_bytes(&session.journal.bytes)
        .ok_or_else(|| anyhow!("journal not the expected {} bytes", PublicOutputs::LEN))?;
    println!("executed in {:.2?} | cycles: {}", dt, session.cycles());
    report(&out);
    println!("host root matches guest: {}", host_root == out.root);
    println!("host liability L = {} (private)", host_l);
    Ok(())
}

/// Prove the guest. `groth16` selects the SNARK-wrapped receipt the on-chain
/// verifier accepts (needs the Docker-based STARK->Groth16 step); otherwise a
/// plain STARK receipt is produced.
fn prove(input: &GuestInput, groth16: bool) -> Result<Receipt> {
    let env = ExecutorEnv::builder().write(input)?.build()?;
    let opts = if groth16 {
        ProverOpts::groth16()
    } else {
        ProverOpts::default()
    };

    println!(
        "proving (real {} proof)...",
        if groth16 { "STARK->Groth16" } else { "STARK" }
    );
    let t0 = Instant::now();
    let prove_info = default_prover().prove_with_opts(env, SOLVENT_GUEST_ELF, &opts)?;
    let dt = t0.elapsed();

    let receipt = prove_info.receipt;
    receipt
        .verify(SOLVENT_GUEST_ID)
        .context("receipt verification failed")?;
    println!("proved + verified in {:.2?}", dt);
    Ok(receipt)
}

fn decode_journal(receipt: &Receipt) -> Result<PublicOutputs> {
    PublicOutputs::from_bytes(&receipt.journal.bytes)
        .ok_or_else(|| anyhow!("journal not the expected {} bytes", PublicOutputs::LEN))
}

fn cmd_prove(args: &[String]) -> Result<()> {
    let input = build_input(args)?;
    let receipt = prove(&input, has_flag(args, "--groth16"))?;
    report(&decode_journal(&receipt)?);
    Ok(())
}

/// The three byte strings the on-chain verifier consumes, all hex-encoded.
struct OnChainArtifacts {
    /// `selector(4) || groth16_seal` — the encoding the RISC Zero Stellar verifier expects.
    seal: String,
    /// The guest image id, canonical 32-byte order.
    image_id: String,
    /// The exact journal bytes the contract will `sha256` and parse.
    public_outputs: String,
}

/// Derive the verifier inputs from a Groth16 receipt. The seal is
/// `verifier_selector(4) || groth16.seal`, matching risc0's `encode_seal`; the
/// contract itself computes `sha256(public_outputs)` as the journal digest, so
/// the public outputs bind to the receipt.
fn artifacts(receipt: &Receipt) -> Result<OnChainArtifacts> {
    let groth16 = receipt
        .inner
        .groth16()
        .map_err(|e| anyhow!("not a Groth16 receipt ({e}); the proof must be Groth16-wrapped"))?;

    // selector = first 4 bytes of the Groth16 verifier-parameters digest.
    let selector = &groth16.verifier_parameters.as_bytes()[..4];
    let mut seal = Vec::with_capacity(selector.len() + groth16.seal.len());
    seal.extend_from_slice(selector);
    seal.extend_from_slice(&groth16.seal);

    let image_id = Digest::from(SOLVENT_GUEST_ID);

    Ok(OnChainArtifacts {
        seal: hex(&seal),
        image_id: hex(image_id.as_bytes()),
        public_outputs: hex(&receipt.journal.bytes),
    })
}

fn write_file(dir: &Path, name: &str, contents: &str) -> Result<PathBuf> {
    let path = dir.join(name);
    std::fs::write(&path, contents).with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

/// Read a non-empty deployment value from the environment.
fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn stellar_invoke(network: &str, source: &str, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("stellar");
    cmd.arg("contract")
        .arg("invoke")
        .arg("--network")
        .arg(network)
        .arg("--source-account")
        .arg(source);
    cmd.args(args);
    println!(
        "$ stellar contract invoke --network {network} --source-account {source} {}",
        args.join(" ")
    );
    let output = cmd.output().context("running stellar CLI")?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        bail!("stellar invoke failed: {stderr}");
    }
    if !stderr.is_empty() {
        eprintln!("{stderr}");
    }
    Ok(stdout)
}

fn cmd_submit(args: &[String]) -> Result<()> {
    // The on-chain path must bind R to live reserves — never the local-dev
    // covering-margin fallback. Refuse to submit an attestation whose reserve
    // total was fabricated rather than read from Stellar.
    if arg_str(args, "--reserves").is_none() {
        bail!(
            "submit requires --reserves <file>: an on-chain attestation must bind the reserve \
             total to live Stellar balances, not the local-dev margin fallback (that fallback is \
             only for `exec`/`prove`)"
        );
    }
    let input = build_input(args)?;
    let receipt = prove(&input, true)?;
    let out = decode_journal(&receipt)?;
    report(&out);

    let art = artifacts(&receipt)?;

    // Persist the artifacts so the on-chain call is reproducible.
    let out_dir = arg_str(args, "--out")
        .unwrap_or_else(|| format!("{}/../scripts/phase3", env!("CARGO_MANIFEST_DIR")));
    let dir = PathBuf::from(&out_dir);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    write_file(&dir, "seal.hex", &art.seal)?;
    write_file(&dir, "image_id.hex", &art.image_id)?;
    write_file(&dir, "public_outputs.hex", &art.public_outputs)?;
    println!("wrote on-chain artifacts to {}", dir.display());
    println!("  image_id = {}", art.image_id);

    // Drive the contract when the deployment env is configured. The verifier and
    // image id are pinned in the contract at deploy time, so `submit` no longer
    // takes them — they cannot be supplied by the caller.
    let (Some(app), Some(source), Some(prover)) = (
        env_var("APP_ID"),
        env_var("STELLAR_SOURCE"),
        env_var("PROVER"),
    ) else {
        println!(
            "\ndeployment env not set (APP_ID / STELLAR_SOURCE / PROVER);\n\
             artifacts written but no on-chain submit was made."
        );
        return Ok(());
    };
    let network = env_var("STELLAR_NETWORK").unwrap_or_else(|| "testnet".to_string());

    println!("\n== submit on-chain ==");
    let id = stellar_invoke(
        &network,
        &source,
        &[
            "--id",
            &app,
            "--send=yes",
            "--",
            "submit",
            "--seal",
            &art.seal,
            "--public_outputs",
            &art.public_outputs,
            "--prover",
            &prover,
        ],
    )?;
    println!("submit returned attestation id: {id}");

    println!("\n== latest() ==");
    let latest = stellar_invoke(&network, &source, &["--id", &app, "--", "latest"])?;
    println!("{latest}");

    // Confirm the stored root matches the proof we just submitted. The previous
    // implementation did a raw substring match over the CLI text, which a
    // coincidental substring elsewhere in the output could satisfy. Instead, parse
    // the `latest()` result as JSON and compare the `root` field structurally.
    confirm_latest_root(&latest, &out.root)?;
    Ok(())
}

/// Confirm that the `root` field of a `latest()` result equals `want_root`.
///
/// `stellar contract invoke` prints the function's return value as JSON on
/// stdout. `latest()` returns `Option<Attestation>`, so a successful read is a
/// JSON object carrying a `"root"` field — a `BytesN<32>` rendered as a hex
/// string. We decode that field and compare it to the proof root structurally,
/// so an unrelated substring elsewhere in the output cannot pass the check.
///
/// If the output is not the expected JSON shape we fall back to a *precise*
/// match on the exact `"root":"<hex>"` JSON field rather than a bare substring,
/// so the confirmation can never be satisfied by a coincidental hex run.
fn confirm_latest_root(latest: &str, want_root: &[u8; 32]) -> Result<()> {
    let want_hex = hex(want_root);
    let matched = match serde_json::from_str::<serde_json::Value>(latest) {
        Ok(value) => value
            .get("root")
            .and_then(|r| r.as_str())
            // BytesN hex may be upper/lower case depending on CLI version.
            .map(|got| got.eq_ignore_ascii_case(&want_hex))
            .unwrap_or(false),
        // Not JSON we can parse: tighten the substring to the exact JSON field
        // (`"root":"<hex>"`, tolerant of whitespace around the colon) instead of
        // matching the hex anywhere in the text.
        Err(_) => {
            let needle_a = format!("\"root\":\"{want_hex}\"");
            let needle_b = format!("\"root\": \"{want_hex}\"");
            latest.contains(&needle_a) || latest.contains(&needle_b)
        }
    };
    if matched {
        println!("\nOK: latest() attestation root matches the submitted proof.");
        Ok(())
    } else {
        bail!("latest() root did not match the submitted proof root 0x{want_hex}");
    }
}

/// Build the Poseidon2 Merkle-sum tree over a ledger and emit the rows the web
/// app's Neon database serves inclusion paths from: `ledger_entries` (the
/// generated customer rows) and `merkle_nodes` (every tree node, by level/index,
/// with its hash and subtree sum).
///
/// The output is a single idempotent SQL file (`TRUNCATE` + batched `INSERT`s)
/// that loads into the backend's schema (`backend/migrations/0001_init.sql`). The
/// printed root must equal the on-chain attestation root for the same ledger —
/// that is what ties the served paths to the proof. This writes only
/// generated/derived data; the contract stays the source of truth.
///
/// Note: this is a standalone utility. The normal path is the backend's operator
/// API (it owns Neon and ingests ledgers itself); this stays for offline use.
fn cmd_export(args: &[String]) -> Result<()> {
    let path = arg_str(args, "--ledger").ok_or_else(|| anyhow!("--ledger <csv> required"))?;
    let out = arg_str(args, "--out")
        .unwrap_or_else(|| format!("{}/../seed.sql", env!("CARGO_MANIFEST_DIR")));

    // Read the ledger, preserving the customer_id string the UI looks up by, and
    // assigning the same 0-based leaf index the tree (and the guest) use.
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
    let mut rows: Vec<(String, u64, u64)> = Vec::new(); // (customer_id, leaf_index, balance)
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("customer_id") {
            continue;
        }
        let mut cols = line.split(',');
        let customer_id = cols
            .next()
            .ok_or_else(|| anyhow!("malformed row: {line}"))?
            .trim()
            .to_string();
        let bal_col = cols
            .next()
            .ok_or_else(|| anyhow!("malformed row: {line}"))?;
        let balance: i64 = bal_col
            .trim()
            .parse()
            .with_context(|| format!("balance in: {line}"))?;
        if balance < 0 {
            bail!("export refuses a negative balance ({balance}); the proven ledger has none");
        }
        let index = rows.len() as u64;
        rows.push((customer_id, index, balance as u64));
    }
    if rows.is_empty() {
        bail!("ledger is empty");
    }

    let pos = Poseidon2::new();
    let leaves: Vec<(u64, u64)> = rows.iter().map(|(_, i, b)| (*i, *b)).collect();
    let (root, liability) = build_root(&pos, &leaves);
    let levels = build_levels(&pos, &leaves);

    let mut sql = String::new();
    sql.push_str("-- Generated by `solvent export`. Generated customer ledger +\n");
    sql.push_str("-- derived Poseidon2 Merkle-sum nodes. Load into the backend schema (backend/migrations/0001_init.sql).\n");
    sql.push_str(&format!(
        "-- ledger root = 0x{} | accounts = {}\n",
        hex(&root),
        rows.len()
    ));
    sql.push_str("BEGIN;\n");
    sql.push_str("TRUNCATE ledger_entries, merkle_nodes;\n");

    // ledger_entries (customer_id, leaf_index, balance), batched.
    write_insert(
        &mut sql,
        "INSERT INTO ledger_entries (customer_id, leaf_index, balance) VALUES",
        rows.iter()
            .map(|(cid, idx, bal)| format!("('{}', {}, {})", cid.replace('\'', "''"), idx, bal)),
    );

    // merkle_nodes (level, idx, hash, subtree_sum), batched.
    let node_values = levels.iter().enumerate().flat_map(|(level, nodes)| {
        nodes
            .iter()
            .enumerate()
            .map(move |(idx, n)| format!("({}, {}, '{}', {})", level, idx, hex(&n.hash), n.sum))
    });
    write_insert(
        &mut sql,
        "INSERT INTO merkle_nodes (level, idx, hash, subtree_sum) VALUES",
        node_values,
    );

    sql.push_str("COMMIT;\n");

    let out_path = PathBuf::from(&out);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(&out_path, sql).with_context(|| format!("writing {}", out_path.display()))?;

    let node_count: usize = levels.iter().map(|l| l.len()).sum();
    println!(
        "exported {} accounts, {} merkle nodes, {} levels",
        rows.len(),
        node_count,
        levels.len()
    );
    println!("  root           = 0x{}", hex(&root));
    println!(
        "  liability L    = {} (private; for operator cross-check only)",
        liability
    );
    println!("  wrote SQL to   {}", out_path.display());
    println!("  the root above must equal the on-chain attestation root for this ledger.");
    Ok(())
}

/// Append a multi-row `INSERT`, chunked to keep individual statements small.
fn write_insert(sql: &mut String, header: &str, values: impl Iterator<Item = String>) {
    const BATCH: usize = 1000;
    let mut batch: Vec<String> = Vec::with_capacity(BATCH);
    let flush = |sql: &mut String, batch: &mut Vec<String>| {
        if batch.is_empty() {
            return;
        }
        sql.push_str(header);
        sql.push('\n');
        sql.push_str(&batch.join(",\n"));
        sql.push_str(";\n");
        batch.clear();
    };
    for v in values {
        batch.push(v);
        if batch.len() == BATCH {
            flush(sql, &mut batch);
        }
    }
    flush(sql, &mut batch);
}

fn cmd_reserves(args: &[String]) -> Result<()> {
    let path = arg_str(args, "--reserves").ok_or_else(|| anyhow!("--reserves <file> required"))?;
    let r = reserves::read_reserves(&path)?;
    println!("live reserve read bound @ ledger sequence {}:", r.sequence);
    for (a, bal, modified) in &r.per_account {
        println!(
            "  {a}  {} XLM ({} stroops) (last modified @ ledger {modified})",
            bal / 10_000_000,
            bal
        );
    }
    println!(
        "R = {} stroops ({} XLM, native)",
        r.total,
        r.total / 10_000_000
    );
    if r.per_asset.iter().any(|(a, _)| a != "native") {
        println!("per-asset reserves held (native counts toward coverage; others disclosed):");
        for (asset, amt) in &r.per_asset {
            println!("  {asset}  {amt} (1e-7 units)");
        }
    }
    Ok(())
}

/// Print the current guest image id (hex). The deploy step pins this into the
/// contract's constructor, so only proofs from *this* guest are ever accepted.
fn cmd_image_id() -> Result<()> {
    println!("{}", hex(Digest::from(SOLVENT_GUEST_ID).as_bytes()));
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("exec") => cmd_exec(&args[2..]),
        Some("prove") => cmd_prove(&args[2..]),
        Some("submit") => cmd_submit(&args[2..]),
        Some("reserves") => cmd_reserves(&args[2..]),
        Some("export") => cmd_export(&args[2..]),
        Some("image-id") => cmd_image_id(),
        _ => {
            eprintln!(
                "usage:\n  \
                 solvent exec     --ledger <csv> [--margin N] [--seq N] [--ts N]\n  \
                 solvent prove    --ledger <csv> [--margin N] [--seq N] [--ts N] [--groth16]\n  \
                 solvent submit   --ledger <csv> --reserves <file> [--ts N] [--out DIR]\n  \
                 solvent reserves --reserves <file>\n  \
                 solvent export   --ledger <csv> [--out seed.sql]\n  \
                 solvent image-id"
            );
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    // --------------------------------- hex -------------------------------------

    #[test]
    fn hex_empty() {
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn hex_single_bytes() {
        assert_eq!(hex(&[0x00]), "00");
        assert_eq!(hex(&[0x0f]), "0f");
        assert_eq!(hex(&[0xff]), "ff");
        assert_eq!(hex(&[0xab]), "ab");
    }

    #[test]
    fn hex_multiple_bytes_preserves_order_and_padding() {
        assert_eq!(hex(&[0xab, 0x01, 0x00, 0xff]), "ab0100ff");
    }

    #[test]
    fn hex_length_is_two_per_byte() {
        assert_eq!(hex(&[0u8; 32]).len(), 64);
    }

    // ------------------------------ arg parsing --------------------------------

    #[test]
    fn arg_u64_reads_value_after_key() {
        assert_eq!(arg_u64(&s(&["--count", "42"]), "--count"), Some(42));
    }

    #[test]
    fn arg_u64_absent_is_none() {
        assert_eq!(arg_u64(&s(&["--other", "1"]), "--count"), None);
    }

    #[test]
    fn arg_u64_non_numeric_is_none() {
        assert_eq!(arg_u64(&s(&["--count", "abc"]), "--count"), None);
    }

    #[test]
    fn arg_u64_key_at_end_is_none() {
        assert_eq!(arg_u64(&s(&["--count"]), "--count"), None);
    }

    #[test]
    fn arg_u64_picks_first_occurrence() {
        assert_eq!(arg_u64(&s(&["--seq", "5", "--seq", "9"]), "--seq"), Some(5));
    }

    #[test]
    fn arg_str_reads_and_absent() {
        assert_eq!(
            arg_str(&s(&["--ledger", "a.csv"]), "--ledger"),
            Some("a.csv".to_string())
        );
        assert_eq!(arg_str(&s(&["--x", "y"]), "--ledger"), None);
    }

    #[test]
    fn has_flag_detects_presence() {
        assert!(has_flag(&s(&["--groth16"]), "--groth16"));
        assert!(!has_flag(&s(&["--other"]), "--groth16"));
    }

    // ------------------------------ read_ledger --------------------------------

    fn write_temp(name: &str, contents: &str) -> PathBuf {
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn read_ledger_assigns_zero_based_ids_and_parses_balances() {
        let p = write_temp(
            "solvent_test_basic.csv",
            "customer_id,balance\ncust-0,10\ncust-1,20\ncust-2,30\n",
        );
        let entries = read_ledger(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).ok();
        assert_eq!(entries.len(), 3);
        assert_eq!((entries[0].id, entries[0].balance), (0, 10));
        assert_eq!((entries[1].id, entries[1].balance), (1, 20));
        assert_eq!((entries[2].id, entries[2].balance), (2, 30));
    }

    #[test]
    fn read_ledger_does_not_drop_ids_that_look_like_the_header() {
        // Regression: a real customer_id beginning with "customer_id" (the header
        // is matched EXACTLY, not by prefix) must be kept as a data row. Dropping it
        // would shift every later leaf index and understate the proven liability.
        let p = write_temp(
            "solvent_test_headerlike.csv",
            "customer_id,balance\ncustomer_id_007,10\ncustomer_identity,20\ncust-2,30\n",
        );
        let entries = read_ledger(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).ok();
        assert_eq!(entries.len(), 3);
        assert_eq!((entries[0].id, entries[0].balance), (0, 10));
        assert_eq!((entries[1].id, entries[1].balance), (1, 20));
        assert_eq!((entries[2].id, entries[2].balance), (2, 30));
    }

    #[test]
    fn read_ledger_parses_balance_after_a_quoted_comma_id() {
        // Regression: the prover RFC-4180-quotes a customer_id containing commas
        // (e.g. `"acme,inc"`). Taking the LAST field as the balance keeps parsing
        // correct where a naive split-on-first-comma would read `inc"` and fail.
        let p = write_temp(
            "solvent_test_quoted.csv",
            "customer_id,balance\n\"acme,inc\",100\n\"a,b,c\",250\ncust-2,30\n",
        );
        let entries = read_ledger(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).ok();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].balance, 100);
        assert_eq!(entries[1].balance, 250);
        assert_eq!(entries[2].balance, 30);
    }

    #[test]
    fn read_ledger_skips_header_and_blank_lines() {
        let p = write_temp(
            "solvent_test_blanks.csv",
            "customer_id,balance\n\ncust-0,5\n\n  \ncust-1,7\n",
        );
        let entries = read_ledger(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).ok();
        // Ids stay contiguous over data rows only (blank lines do not consume ids).
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, 0);
        assert_eq!(entries[1].id, 1);
    }

    #[test]
    fn read_ledger_accepts_negative_balance_for_guest_to_reject() {
        // The host does not reject negatives; the signed balance reaches the
        // guest's non-negative constraint. (Only `export` refuses negatives.)
        let p = write_temp("solvent_test_neg.csv", "customer_id,balance\ncust-0,-5\n");
        let entries = read_ledger(p.to_str().unwrap()).unwrap();
        std::fs::remove_file(&p).ok();
        assert_eq!(entries[0].balance, -5);
    }

    #[test]
    fn read_ledger_empty_is_error() {
        let p = write_temp("solvent_test_empty.csv", "customer_id,balance\n");
        let res = read_ledger(p.to_str().unwrap());
        std::fs::remove_file(&p).ok();
        assert!(res.is_err());
    }

    #[test]
    fn read_ledger_malformed_row_is_error() {
        let p = write_temp(
            "solvent_test_malformed.csv",
            "customer_id,balance\nnocomma\n",
        );
        let res = read_ledger(p.to_str().unwrap());
        std::fs::remove_file(&p).ok();
        assert!(res.is_err());
    }

    #[test]
    fn read_ledger_missing_file_is_error() {
        assert!(read_ledger("/nonexistent/path/solvent_nope.csv").is_err());
    }
}
