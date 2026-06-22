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

pub async fn find_for_custodian(
    db: &PgPool,
    custodian_id: Uuid,
) -> AppResult<Option<Schedule>> {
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

/// Record that a schedule fired and set its next fire time.
pub async fn mark_fired(
    db: &PgPool,
    id: Uuid,
    last_run_at: DateTime<Utc>,
    next_run_at: Option<DateTime<Utc>>,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE schedules SET last_run_at = $2, next_run_at = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(last_run_at)
    .bind(next_run_at)
    .execute(db)
    .await?;
    Ok(())
}
