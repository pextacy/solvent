//! Ledger, ledger-entry, and Merkle-node persistence.
//!
//! A ledger is created in `draft` with its entries, then `commit` builds the
//! Poseidon2 Merkle-sum tree (via `solvent_crypto`) and writes every node in one
//! transaction, recording the root. Entries and nodes are inserted with UNNEST so
//! a 10k-account ledger loads in a couple of round-trips, not 10k.

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::inclusion::{tree_node_rows, StoredNode};
use crate::domain::models::{Ledger, LedgerEntry};
use crate::error::{AppError, AppResult};

/// One generated customer row supplied at ledger creation.
pub struct InputEntry {
    pub customer_id: String,
    pub balance: i64,
}

/// Create a draft ledger and insert its entries. Leaf indices are assigned by row
/// order, matching the order the guest and the tree use.
pub async fn create_with_entries(
    db: &PgPool,
    custodian_id: Uuid,
    label: &str,
    entries: &[InputEntry],
) -> AppResult<Ledger> {
    if entries.is_empty() {
        return Err(AppError::BadRequest("ledger has no entries".into()));
    }
    for e in entries {
        if e.balance < 0 {
            return Err(AppError::BadRequest(format!(
                "negative balance for {} is not allowed; the proven ledger has none",
                e.customer_id
            )));
        }
    }

    let mut tx = db.begin().await?;

    let ledger = sqlx::query_as::<_, Ledger>(
        r#"
        INSERT INTO ledgers (custodian_id, label, status, account_count)
        VALUES ($1, $2, 'draft', $3)
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(label)
    .bind(entries.len() as i32)
    .fetch_one(&mut *tx)
    .await?;

    let customer_ids: Vec<String> = entries.iter().map(|e| e.customer_id.clone()).collect();
    let leaf_indices: Vec<i64> = (0..entries.len() as i64).collect();
    let balances: Vec<i64> = entries.iter().map(|e| e.balance).collect();

    sqlx::query(
        r#"
        INSERT INTO ledger_entries (ledger_id, customer_id, leaf_index, balance)
        SELECT $1, c, i, b
        FROM unnest($2::text[], $3::bigint[], $4::bigint[]) AS t(c, i, b)
        "#,
    )
    .bind(ledger.id)
    .bind(&customer_ids)
    .bind(&leaf_indices)
    .bind(&balances)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(ledger)
}

/// Build the Merkle-sum tree over a draft ledger's entries, persist every node,
/// and mark the ledger committed with its root. Idempotent: re-committing rebuilds
/// the nodes from the same entries and yields the same root.
pub async fn commit(db: &PgPool, ledger_id: Uuid) -> AppResult<Ledger> {
    // Confirm the ledger exists up front so a missing one is a clear 404 (distinct
    // from the "no entries" error below). The FOR UPDATE inside the write
    // transaction re-checks and serializes concurrent commits.
    find(db, ledger_id)
        .await?
        .ok_or_else(|| AppError::NotFound("ledger".into()))?;

    // Read entries in leaf order. Entries are immutable once the ledger is created
    // (there is no entry-mutation path), so reading them outside the write
    // transaction is consistent — and it lets the CPU-heavy tree build run off the
    // async runtime and off a held connection.
    let entries = sqlx::query_as::<_, LedgerEntry>(
        "SELECT customer_id, leaf_index, balance FROM ledger_entries WHERE ledger_id = $1 ORDER BY leaf_index",
    )
    .bind(ledger_id)
    .fetch_all(db)
    .await?;
    if entries.is_empty() {
        return Err(AppError::BadRequest(
            "ledger has no entries to commit".into(),
        ));
    }

    let leaves: Vec<(u64, u64)> = entries
        .iter()
        .map(|e| (e.leaf_index as u64, e.balance as u64))
        .collect();
    // Sum with overflow checking: `Iterator::sum` wraps in release builds, which
    // would store a wrong (possibly negative) liability for a pathological ledger.
    let liability: i64 = entries
        .iter()
        .try_fold(0i64, |acc, e| acc.checked_add(e.balance))
        .ok_or_else(|| AppError::BadRequest("ledger liability total overflows i64".into()))?;

    // Build the Poseidon2 Merkle-sum tree off the async runtime: hashing ~2N nodes
    // for a 10k-account ledger is CPU-bound and would otherwise block a tokio
    // worker thread (and pin a pooled DB connection) for its whole duration.
    let nodes = tokio::task::spawn_blocking(move || tree_node_rows(&leaves))
        .await
        .map_err(|e| AppError::Internal(anyhow::anyhow!("tree build task failed: {e}")))?;
    // The root is the single node at the top level.
    let root_hex = nodes
        .iter()
        .max_by_key(|(level, _, _, _)| *level)
        .map(|(_, _, hash, _)| hash.clone())
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("empty tree")))?;

    // Now take the lock and write the tree in one short transaction. Lock the
    // ledger row so two concurrent commits (a double-click, or the scheduler
    // racing a manual run) serialize instead of interleaving on the
    // merkle_nodes delete/insert.
    let mut tx = db.begin().await?;
    sqlx::query_as::<_, Ledger>("SELECT * FROM ledgers WHERE id = $1 FOR UPDATE")
        .bind(ledger_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound("ledger".into()))?;

    // Rebuild nodes from scratch so a re-commit is clean.
    sqlx::query("DELETE FROM merkle_nodes WHERE ledger_id = $1")
        .bind(ledger_id)
        .execute(&mut *tx)
        .await?;

    let levels: Vec<i32> = nodes.iter().map(|(l, _, _, _)| *l).collect();
    let idxs: Vec<i64> = nodes.iter().map(|(_, i, _, _)| *i).collect();
    let hashes: Vec<String> = nodes.iter().map(|(_, _, h, _)| h.clone()).collect();
    let sums: Vec<i64> = nodes.iter().map(|(_, _, _, s)| *s).collect();

    sqlx::query(
        r#"
        INSERT INTO merkle_nodes (ledger_id, level, idx, hash, subtree_sum)
        SELECT $1, lvl, ix, h, s
        FROM unnest($2::int[], $3::bigint[], $4::text[], $5::bigint[]) AS t(lvl, ix, h, s)
        "#,
    )
    .bind(ledger_id)
    .bind(&levels)
    .bind(&idxs)
    .bind(&hashes)
    .bind(&sums)
    .execute(&mut *tx)
    .await?;

    let updated = sqlx::query_as::<_, Ledger>(
        r#"
        UPDATE ledgers
        SET status = 'committed', root = $2, liability = $3, committed_at = now()
        WHERE id = $1
        RETURNING *
        "#,
    )
    .bind(ledger_id)
    .bind(&root_hex)
    .bind(liability)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(updated)
}

pub async fn find(db: &PgPool, id: Uuid) -> AppResult<Option<Ledger>> {
    let row = sqlx::query_as::<_, Ledger>("SELECT * FROM ledgers WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

pub async fn list_for_custodian(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<Ledger>> {
    let rows = sqlx::query_as::<_, Ledger>(
        "SELECT * FROM ledgers WHERE custodian_id = $1 ORDER BY created_at DESC",
    )
    .bind(custodian_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// The most recent committed ledger for a custodian (the default proving target).
pub async fn latest_committed(db: &PgPool, custodian_id: Uuid) -> AppResult<Option<Ledger>> {
    let row = sqlx::query_as::<_, Ledger>(
        "SELECT * FROM ledgers WHERE custodian_id = $1 AND status = 'committed' ORDER BY committed_at DESC LIMIT 1",
    )
    .bind(custodian_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// A committed ledger whose root matches `root_hex`, used to link an attestation
/// back to the ledger it proved.
pub async fn find_by_root(
    db: &PgPool,
    custodian_id: Uuid,
    root_hex: &str,
) -> AppResult<Option<Ledger>> {
    let row = sqlx::query_as::<_, Ledger>(
        "SELECT * FROM ledgers WHERE custodian_id = $1 AND root = $2 LIMIT 1",
    )
    .bind(custodian_id)
    .bind(root_hex)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn find_entry(
    db: &PgPool,
    ledger_id: Uuid,
    customer_id: &str,
) -> AppResult<Option<LedgerEntry>> {
    let row = sqlx::query_as::<_, LedgerEntry>(
        "SELECT customer_id, leaf_index, balance FROM ledger_entries WHERE ledger_id = $1 AND customer_id = $2",
    )
    .bind(ledger_id)
    .bind(customer_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Highest node level in a committed ledger's tree (the root level).
pub async fn max_level(db: &PgPool, ledger_id: Uuid) -> AppResult<Option<i32>> {
    let row: Option<(Option<i32>,)> =
        sqlx::query_as("SELECT max(level) FROM merkle_nodes WHERE ledger_id = $1")
            .bind(ledger_id)
            .fetch_optional(db)
            .await?;
    Ok(row.and_then(|r| r.0))
}

/// Fetch the specific (level, idx) sibling nodes an inclusion path needs.
pub async fn fetch_nodes(
    db: &PgPool,
    ledger_id: Uuid,
    coords: &[(i32, i64)],
) -> AppResult<Vec<StoredNode>> {
    if coords.is_empty() {
        return Ok(Vec::new());
    }
    let levels: Vec<i32> = coords.iter().map(|c| c.0).collect();
    let idxs: Vec<i64> = coords.iter().map(|c| c.1).collect();
    let rows = sqlx::query_as::<_, (i32, i64, String, i64)>(
        r#"
        SELECT m.level, m.idx, m.hash, m.subtree_sum
        FROM merkle_nodes m
        JOIN unnest($2::int[], $3::bigint[]) AS w(level, idx)
          ON m.level = w.level AND m.idx = w.idx
        WHERE m.ledger_id = $1
        "#,
    )
    .bind(ledger_id)
    .bind(&levels)
    .bind(&idxs)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(level, idx, hash, subtree_sum)| StoredNode {
            level,
            idx,
            hash,
            subtree_sum,
        })
        .collect())
}

/// Dump a committed ledger's entries in leaf order, for the prover worker to write
/// a CSV the host binary consumes.
pub async fn entries_in_order(db: &PgPool, ledger_id: Uuid) -> AppResult<Vec<LedgerEntry>> {
    let rows = sqlx::query_as::<_, LedgerEntry>(
        "SELECT customer_id, leaf_index, balance FROM ledger_entries WHERE ledger_id = $1 ORDER BY leaf_index",
    )
    .bind(ledger_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}
