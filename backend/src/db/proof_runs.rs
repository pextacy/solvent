//! Proof-run persistence. A run moves queued -> running -> succeeded|failed, with
//! its logs and the resulting on-chain attestation recorded.

use chrono::Utc;
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::ProofRun;
use crate::error::AppResult;

pub async fn enqueue(
    db: &PgPool,
    custodian_id: Uuid,
    ledger_id: Uuid,
    trigger: &str,
) -> AppResult<ProofRun> {
    let row = sqlx::query_as::<_, ProofRun>(
        r#"
        INSERT INTO proof_runs (custodian_id, ledger_id, status, trigger)
        VALUES ($1, $2, 'queued', $3)
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(ledger_id)
    .bind(trigger)
    .fetch_one(db)
    .await?;
    Ok(row)
}

/// Atomically claim the oldest queued run, flipping it to `running`. Returns
/// `None` if the queue is empty. The `UPDATE ... WHERE id = (SELECT ... FOR UPDATE
/// SKIP LOCKED)` pattern lets multiple prover workers run safely.
pub async fn claim_next(db: &PgPool) -> AppResult<Option<ProofRun>> {
    let row = sqlx::query_as::<_, ProofRun>(
        r#"
        UPDATE proof_runs
        SET status = 'running', started_at = now()
        WHERE id = (
            SELECT id FROM proof_runs
            WHERE status = 'queued'
            ORDER BY created_at
            FOR UPDATE SKIP LOCKED
            LIMIT 1
        )
        RETURNING *
        "#,
    )
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn append_logs(db: &PgPool, id: Uuid, chunk: &str) -> AppResult<()> {
    sqlx::query("UPDATE proof_runs SET logs = logs || $2 WHERE id = $1")
        .bind(id)
        .bind(chunk)
        .execute(db)
        .await?;
    Ok(())
}

pub struct Success {
    pub reserve_total: Option<i64>,
    pub reserve_sequence: Option<i64>,
    pub root: Option<String>,
    pub solvent: Option<bool>,
    pub onchain_attestation_id: Option<i64>,
}

pub async fn mark_succeeded(db: &PgPool, id: Uuid, s: Success) -> AppResult<()> {
    // Only a still-`running` run may transition to `succeeded`. Guards the (now
    // very unlikely, given the reaper threshold exceeds the prover cap) case where
    // a run was already reaped to `failed`: we must not resurrect it to succeeded.
    sqlx::query(
        r#"
        UPDATE proof_runs
        SET status = 'succeeded', finished_at = $2,
            reserve_total = $3, reserve_sequence = $4, root = $5,
            solvent = $6, onchain_attestation_id = $7
        WHERE id = $1 AND status = 'running'
        "#,
    )
    .bind(id)
    .bind(Utc::now())
    .bind(s.reserve_total)
    .bind(s.reserve_sequence)
    .bind(s.root)
    .bind(s.solvent)
    .bind(s.onchain_attestation_id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn mark_failed(db: &PgPool, id: Uuid, error: &str) -> AppResult<()> {
    sqlx::query(
        "UPDATE proof_runs SET status = 'failed', error = $2, finished_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(error)
    .bind(Utc::now())
    .execute(db)
    .await?;
    Ok(())
}

/// Reap orphaned runs: any run still `running` whose `started_at` is older than
/// `timeout_secs` is moved to `failed`. This recovers from a prover process that
/// died mid-run (crash, redeploy, OOM) — otherwise its run would be stuck
/// `running` forever and the queue could stall. Returns how many were reaped.
pub async fn reap_stuck_running(db: &PgPool, timeout_secs: i64) -> AppResult<u64> {
    let res = sqlx::query(
        r#"
        UPDATE proof_runs
        SET status = 'failed',
            error = COALESCE(error, '') ||
                'run exceeded the running timeout and was reaped as orphaned',
            finished_at = now()
        WHERE status = 'running'
          AND started_at IS NOT NULL
          AND started_at < now() - make_interval(secs => $1::double precision)
        "#,
    )
    .bind(timeout_secs as f64)
    .execute(db)
    .await?;
    Ok(res.rows_affected())
}

pub async fn find(db: &PgPool, id: Uuid) -> AppResult<Option<ProofRun>> {
    let row = sqlx::query_as::<_, ProofRun>("SELECT * FROM proof_runs WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

pub async fn list_for_custodian(
    db: &PgPool,
    custodian_id: Uuid,
    limit: i64,
) -> AppResult<Vec<ProofRun>> {
    let rows = sqlx::query_as::<_, ProofRun>(
        "SELECT * FROM proof_runs WHERE custodian_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(custodian_id)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows)
}
