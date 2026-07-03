//! API usage rollup persistence (billing foundation).

use chrono::NaiveDate;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::AppResult;

/// One day's total requests for a custodian (summed across all its keys).
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct UsageDay {
    pub day: NaiveDate,
    pub requests: i64,
}

/// Per-key request totals over a window, joined to the key's display fields.
#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageByKey {
    pub api_key_id: Uuid,
    pub key_name: Option<String>,
    pub key_prefix: Option<String>,
    pub requests: i64,
}

/// Increment today's (UTC) rollup row for `(custodian, key)` by `count`. Upserts
/// so the first flush of a day creates the row and later flushes add to it.
pub async fn add_requests(
    db: &sqlx::PgPool,
    custodian_id: Uuid,
    api_key_id: Uuid,
    count: i64,
) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO api_usage (custodian_id, api_key_id, day, requests, updated_at)
        VALUES ($1, $2, (now() AT TIME ZONE 'UTC')::date, $3, now())
        ON CONFLICT (custodian_id, api_key_id, day)
        DO UPDATE SET requests = api_usage.requests + EXCLUDED.requests,
                      updated_at = now()
        "#,
    )
    .bind(custodian_id)
    .bind(api_key_id)
    .bind(count)
    .execute(db)
    .await?;
    Ok(())
}

/// Daily request totals for a custodian over the last `days` UTC days, newest
/// first.
pub async fn daily_totals(
    db: &sqlx::PgPool,
    custodian_id: Uuid,
    days: i64,
) -> AppResult<Vec<UsageDay>> {
    let rows = sqlx::query_as::<_, UsageDay>(
        r#"
        SELECT day, sum(requests)::bigint AS requests
        FROM api_usage
        WHERE custodian_id = $1
          AND day >= (now() AT TIME ZONE 'UTC')::date - ($2::int - 1)
        GROUP BY day
        ORDER BY day DESC
        "#,
    )
    .bind(custodian_id)
    .bind(days)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Per-key request totals for a custodian over the last `days` UTC days.
pub async fn totals_by_key(
    db: &sqlx::PgPool,
    custodian_id: Uuid,
    days: i64,
) -> AppResult<Vec<UsageByKey>> {
    let rows = sqlx::query_as::<_, UsageByKey>(
        r#"
        SELECT u.api_key_id,
               k.name AS key_name,
               k.key_prefix AS key_prefix,
               sum(u.requests)::bigint AS requests
        FROM api_usage u
        LEFT JOIN api_keys k ON k.id = u.api_key_id
        WHERE u.custodian_id = $1
          AND u.day >= (now() AT TIME ZONE 'UTC')::date - ($2::int - 1)
        GROUP BY u.api_key_id, k.name, k.key_prefix
        ORDER BY requests DESC
        "#,
    )
    .bind(custodian_id)
    .bind(days)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Total requests for a custodian over the last `days` UTC days.
pub async fn total_requests(db: &sqlx::PgPool, custodian_id: Uuid, days: i64) -> AppResult<i64> {
    let row: (Option<i64>,) = sqlx::query_as(
        r#"
        SELECT sum(requests)::bigint
        FROM api_usage
        WHERE custodian_id = $1
          AND day >= (now() AT TIME ZONE 'UTC')::date - ($2::int - 1)
        "#,
    )
    .bind(custodian_id)
    .bind(days)
    .fetch_one(db)
    .await?;
    Ok(row.0.unwrap_or(0))
}
