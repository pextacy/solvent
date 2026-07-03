//! Re-attestation schedule persistence.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::Schedule;
use crate::error::AppResult;

/// Create or replace a custodian's schedule (one per custodian).
pub async fn upsert(
    db: &PgPool,
    custodian_id: Uuid,
    ledger_id: Option<Uuid>,
    cron: &str,
    enabled: bool,
    next_run_at: Option<DateTime<Utc>>,
) -> AppResult<Schedule> {
    let row = sqlx::query_as::<_, Schedule>(
        r#"
        INSERT INTO schedules (custodian_id, ledger_id, cron, enabled, next_run_at)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (custodian_id) DO UPDATE
        SET ledger_id = EXCLUDED.ledger_id,
            cron = EXCLUDED.cron,
            enabled = EXCLUDED.enabled,
            next_run_at = EXCLUDED.next_run_at,
            updated_at = now()
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(ledger_id)
    .bind(cron)
    .bind(enabled)
    .bind(next_run_at)
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn find_for_custodian(db: &PgPool, custodian_id: Uuid) -> AppResult<Option<Schedule>> {
    let row = sqlx::query_as::<_, Schedule>("SELECT * FROM schedules WHERE custodian_id = $1")
        .bind(custodian_id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

/// All enabled schedules whose next_run_at is due (<= now). The scheduler worker
/// uses this to decide which custodians to re-prove.
pub async fn due(db: &PgPool, now: DateTime<Utc>) -> AppResult<Vec<Schedule>> {
    let rows = sqlx::query_as::<_, Schedule>(
        "SELECT * FROM schedules WHERE enabled = TRUE AND next_run_at IS NOT NULL AND next_run_at <= $1",
    )
    .bind(now)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Atomically claim a due schedule by advancing its fire time, but ONLY if it has
/// not been advanced since the caller read it (a compare-and-swap on
/// `next_run_at`). Returns `true` if this caller won the claim.
///
/// This is what makes the scheduler safe to run on more than one instance: every
/// instance reads the same `due()` set, but the database lets exactly one win the
/// CAS for a given fire. Losers get `false` and must not enqueue, so a schedule
/// fires once even with no leader election. It is also crash-safe: the schedule is
/// advanced as part of the claim, so a crash after claiming skips at most one fire
/// rather than wedging the schedule or firing it twice.
pub async fn claim_due(
    db: &PgPool,
    id: Uuid,
    expected_next_run_at: DateTime<Utc>,
    last_run_at: DateTime<Utc>,
    next_run_at: Option<DateTime<Utc>>,
) -> AppResult<bool> {
    let res = sqlx::query(
        "UPDATE schedules SET last_run_at = $3, next_run_at = $4, updated_at = now() \
         WHERE id = $1 AND next_run_at = $2",
    )
    .bind(id)
    .bind(expected_next_run_at)
    .bind(last_run_at)
    .bind(next_run_at)
    .execute(db)
    .await?;
    Ok(res.rows_affected() == 1)
}
