//! Attestation-mirror persistence. Rows are written by the indexer from real
//! on-chain reads; the contract remains the source of truth.

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::Attestation;
use crate::error::AppResult;

pub struct MirrorRow {
    pub onchain_id: i64,
    pub result: bool,
    pub timestamp: i64,
    pub root: String,
    pub prover: String,
    pub reserve_sequence: i64,
    pub ledger_id: Option<Uuid>,
}

/// Insert a mirrored attestation. Idempotent on (custodian_id, onchain_id).
pub async fn upsert(db: &PgPool, custodian_id: Uuid, r: MirrorRow) -> AppResult<()> {
    sqlx::query(
        r#"
        INSERT INTO attestations
            (custodian_id, onchain_id, result, timestamp, root, prover, reserve_sequence, ledger_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        ON CONFLICT (custodian_id, onchain_id) DO NOTHING
        "#,
    )
    .bind(custodian_id)
    .bind(r.onchain_id)
    .bind(r.result)
    .bind(r.timestamp)
    .bind(r.root)
    .bind(r.prover)
    .bind(r.reserve_sequence)
    .bind(r.ledger_id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn latest(db: &PgPool, custodian_id: Uuid) -> AppResult<Option<Attestation>> {
    let row = sqlx::query_as::<_, Attestation>(
        "SELECT * FROM attestations WHERE custodian_id = $1 ORDER BY onchain_id DESC LIMIT 1",
    )
    .bind(custodian_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn by_onchain_id(
    db: &PgPool,
    custodian_id: Uuid,
    onchain_id: i64,
) -> AppResult<Option<Attestation>> {
    let row = sqlx::query_as::<_, Attestation>(
        "SELECT * FROM attestations WHERE custodian_id = $1 AND onchain_id = $2",
    )
    .bind(custodian_id)
    .bind(onchain_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Paginated history, newest first. `before` excludes ids >= it (cursor).
pub async fn history(
    db: &PgPool,
    custodian_id: Uuid,
    limit: i64,
    before: Option<i64>,
) -> AppResult<Vec<Attestation>> {
    let rows = sqlx::query_as::<_, Attestation>(
        r#"
        SELECT * FROM attestations
        WHERE custodian_id = $1 AND ($2::bigint IS NULL OR onchain_id < $2)
        ORDER BY onchain_id DESC
        LIMIT $3
        "#,
    )
    .bind(custodian_id)
    .bind(before)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// Highest onchain_id mirrored so far (the indexer's high-water mark).
pub async fn max_onchain_id(db: &PgPool, custodian_id: Uuid) -> AppResult<Option<i64>> {
    let row: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT max(onchain_id) FROM attestations WHERE custodian_id = $1")
            .bind(custodian_id)
            .fetch_optional(db)
            .await?;
    Ok(row.and_then(|r| r.0))
}
