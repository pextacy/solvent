//! Reserve-account and reserve-snapshot persistence.

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::{ReserveAccount, ReserveSnapshot};
use crate::error::AppResult;

pub async fn add_account(
    db: &PgPool,
    custodian_id: Uuid,
    account: &str,
    label: Option<&str>,
) -> AppResult<ReserveAccount> {
    let row = sqlx::query_as::<_, ReserveAccount>(
        r#"
        INSERT INTO reserve_accounts (custodian_id, account, label)
        VALUES ($1, $2, $3)
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(account)
    .bind(label)
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn remove_account(db: &PgPool, custodian_id: Uuid, account: &str) -> AppResult<u64> {
    let res = sqlx::query("DELETE FROM reserve_accounts WHERE custodian_id = $1 AND account = $2")
        .bind(custodian_id)
        .bind(account)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

pub async fn list_accounts(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<ReserveAccount>> {
    let rows = sqlx::query_as::<_, ReserveAccount>(
        "SELECT * FROM reserve_accounts WHERE custodian_id = $1 ORDER BY created_at",
    )
    .bind(custodian_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Record an accepted reserve-control proof on an account. The caller has already
/// verified the ed25519 signature; this persists it so the reserve view can show
/// the account is control-proven and at which sequence. Returns the updated row,
/// or `None` if the account does not belong to this custodian.
pub async fn set_control_proof(
    db: &PgPool,
    custodian_id: Uuid,
    account: &str,
    sequence: i64,
    signature_hex: &str,
) -> AppResult<Option<ReserveAccount>> {
    let row = sqlx::query_as::<_, ReserveAccount>(
        r#"
        UPDATE reserve_accounts
        SET control_sequence = $3, control_signature = $4, control_verified_at = now()
        WHERE custodian_id = $1 AND account = $2
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(account)
    .bind(sequence)
    .bind(signature_hex)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Just the account id strings, for the reserve reader.
pub async fn account_ids(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<String>> {
    Ok(list_accounts(db, custodian_id)
        .await?
        .into_iter()
        .map(|a| a.account)
        .collect())
}

pub struct NewSnapshot {
    pub sequence: i64,
    pub total_stroops: i64,
    pub per_account: serde_json::Value,
    pub per_asset: serde_json::Value,
}

pub async fn insert_snapshot(
    db: &PgPool,
    custodian_id: Uuid,
    s: NewSnapshot,
) -> AppResult<ReserveSnapshot> {
    let row = sqlx::query_as::<_, ReserveSnapshot>(
        r#"
        INSERT INTO reserve_snapshots (custodian_id, sequence, total_stroops, per_account, per_asset)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING *
        "#,
    )
    .bind(custodian_id)
    .bind(s.sequence)
    .bind(s.total_stroops)
    .bind(s.per_account)
    .bind(s.per_asset)
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn latest_snapshot(
    db: &PgPool,
    custodian_id: Uuid,
) -> AppResult<Option<ReserveSnapshot>> {
    let row = sqlx::query_as::<_, ReserveSnapshot>(
        "SELECT * FROM reserve_snapshots WHERE custodian_id = $1 ORDER BY taken_at DESC LIMIT 1",
    )
    .bind(custodian_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn snapshot_history(
    db: &PgPool,
    custodian_id: Uuid,
    limit: i64,
) -> AppResult<Vec<ReserveSnapshot>> {
    let rows = sqlx::query_as::<_, ReserveSnapshot>(
        "SELECT * FROM reserve_snapshots WHERE custodian_id = $1 ORDER BY taken_at DESC LIMIT $2",
    )
    .bind(custodian_id)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows)
}
