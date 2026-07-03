//! Webhook endpoint, delivery, and alert-state persistence (premium monitoring).

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::{AlertState, WebhookDelivery, WebhookEndpoint};
use crate::error::AppResult;

// ------------------------------- endpoints ----------------------------------

pub async fn add_endpoint(
    db: &PgPool,
    custodian_id: Uuid,
    url: &str,
    secret: &str,
    description: Option<&str>,
) -> AppResult<WebhookEndpoint> {
    let row = sqlx::query_as::<_, WebhookEndpoint>(
        r#"
        INSERT INTO webhook_endpoints (custodian_id, url, secret, description)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(url)
    .bind(secret)
    .bind(description)
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn list_endpoints(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<WebhookEndpoint>> {
    let rows = sqlx::query_as::<_, WebhookEndpoint>(
        "SELECT * FROM webhook_endpoints WHERE custodian_id = $1 ORDER BY created_at",
    )
    .bind(custodian_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Active endpoints only — the set a transition fans out to.
pub async fn active_endpoints(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<WebhookEndpoint>> {
    let rows = sqlx::query_as::<_, WebhookEndpoint>(
        "SELECT * FROM webhook_endpoints WHERE custodian_id = $1 AND active = TRUE ORDER BY created_at",
    )
    .bind(custodian_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// One endpoint by id (any custodian) — used by the deliverer to fetch the
/// target URL and signing secret for a queued delivery.
pub async fn get_endpoint(db: &PgPool, endpoint_id: Uuid) -> AppResult<Option<WebhookEndpoint>> {
    let row = sqlx::query_as::<_, WebhookEndpoint>("SELECT * FROM webhook_endpoints WHERE id = $1")
        .bind(endpoint_id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

/// One endpoint by id, scoped to a custodian — used by operator actions that must
/// not reach another tenant's endpoint.
pub async fn get_endpoint_for(
    db: &PgPool,
    custodian_id: Uuid,
    endpoint_id: Uuid,
) -> AppResult<Option<WebhookEndpoint>> {
    let row = sqlx::query_as::<_, WebhookEndpoint>(
        "SELECT * FROM webhook_endpoints WHERE id = $1 AND custodian_id = $2",
    )
    .bind(endpoint_id)
    .bind(custodian_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Delete an endpoint by id, scoped to its custodian. Returns rows affected.
pub async fn remove_endpoint(db: &PgPool, custodian_id: Uuid, endpoint_id: Uuid) -> AppResult<u64> {
    let res = sqlx::query("DELETE FROM webhook_endpoints WHERE id = $1 AND custodian_id = $2")
        .bind(endpoint_id)
        .bind(custodian_id)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

pub async fn touch_endpoint_used(db: &PgPool, endpoint_id: Uuid) -> AppResult<()> {
    sqlx::query("UPDATE webhook_endpoints SET last_used_at = now() WHERE id = $1")
        .bind(endpoint_id)
        .execute(db)
        .await?;
    Ok(())
}

// ------------------------------ alert state ----------------------------------

pub async fn get_alert_state(db: &PgPool, custodian_id: Uuid) -> AppResult<Option<AlertState>> {
    let row = sqlx::query_as::<_, AlertState>(
        "SELECT custodian_id, status, fingerprint FROM webhook_alert_state WHERE custodian_id = $1",
    )
    .bind(custodian_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn upsert_alert_state(
    db: &PgPool,
    custodian_id: Uuid,
    status: &str,
    fingerprint: &str,
) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO webhook_alert_state (custodian_id, status, fingerprint, updated_at)
        VALUES ($1, $2, $3, now())
        ON CONFLICT (custodian_id)
        DO UPDATE SET status = EXCLUDED.status,
                      fingerprint = EXCLUDED.fingerprint,
                      updated_at = now()
        "#,
    )
    .bind(custodian_id)
    .bind(status)
    .bind(fingerprint)
    .execute(db)
    .await?;
    Ok(())
}

// ------------------------------ deliveries -----------------------------------

pub async fn enqueue_delivery(
    db: &PgPool,
    endpoint_id: Uuid,
    custodian_id: Uuid,
    event_type: &str,
    payload: &serde_json::Value,
) -> AppResult<WebhookDelivery> {
    let row = sqlx::query_as::<_, WebhookDelivery>(
        r#"
        INSERT INTO webhook_deliveries (endpoint_id, custodian_id, event_type, payload)
        VALUES ($1, $2, $3, $4)
        RETURNING *
        "#,
    )
    .bind(endpoint_id)
    .bind(custodian_id)
    .bind(event_type)
    .bind(payload)
    .fetch_one(db)
    .await?;
    Ok(row)
}

/// Deliveries that are due for a (re)attempt: not yet delivered, under the attempt
/// ceiling, and past their `next_attempt_at` backoff. Newest first, bounded.
pub async fn due_deliveries(
    db: &PgPool,
    max_attempts: i32,
    limit: i64,
) -> AppResult<Vec<WebhookDelivery>> {
    let rows = sqlx::query_as::<_, WebhookDelivery>(
        r#"
        SELECT * FROM webhook_deliveries
        WHERE status <> 'delivered'
          AND attempts < $1
          AND next_attempt_at <= now()
        ORDER BY next_attempt_at
        LIMIT $2
        "#,
    )
    .bind(max_attempts)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Mark a delivery succeeded.
pub async fn mark_delivered(db: &PgPool, delivery_id: Uuid, response_status: i32) -> AppResult<()> {
    sqlx::query(
        r#"
        UPDATE webhook_deliveries
        SET status = 'delivered', attempts = attempts + 1,
            response_status = $2, last_error = NULL, delivered_at = now()
        WHERE id = $1
        "#,
    )
    .bind(delivery_id)
    .bind(response_status)
    .execute(db)
    .await?;
    Ok(())
}

/// Mark a delivery attempt failed, scheduling the next retry at `next_attempt_at`.
pub async fn mark_failed(
    db: &PgPool,
    delivery_id: Uuid,
    response_status: Option<i32>,
    error: &str,
    next_attempt_at: DateTime<Utc>,
) -> AppResult<()> {
    sqlx::query(
        r#"
        UPDATE webhook_deliveries
        SET status = 'failed', attempts = attempts + 1,
            response_status = $2, last_error = $3, next_attempt_at = $4
        WHERE id = $1
        "#,
    )
    .bind(delivery_id)
    .bind(response_status)
    .bind(error)
    .bind(next_attempt_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Delivery log for an endpoint's custodian, newest first, bounded.
pub async fn delivery_log(
    db: &PgPool,
    custodian_id: Uuid,
    limit: i64,
) -> AppResult<Vec<WebhookDelivery>> {
    let rows = sqlx::query_as::<_, WebhookDelivery>(
        "SELECT * FROM webhook_deliveries WHERE custodian_id = $1 ORDER BY created_at DESC LIMIT $2",
    )
    .bind(custodian_id)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows)
}
