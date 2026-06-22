//! API-key persistence. Only the SHA-256 hash of a token is stored.

use chrono::Utc;
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::ApiKey;
use crate::error::AppResult;

pub struct NewApiKey {
    pub custodian_id: Option<Uuid>,
    pub name: String,
    pub key_hash: String,
    pub key_prefix: String,
    pub scopes: Vec<String>,
}

pub async fn create(db: &PgPool, k: NewApiKey) -> AppResult<ApiKey> {
    let row = sqlx::query_as::<_, ApiKey>(
        r#"
        INSERT INTO api_keys (custodian_id, name, key_hash, key_prefix, scopes)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING *
        "#,
    )
    .bind(k.custodian_id)
    .bind(k.name)
    .bind(k.key_hash)
    .bind(k.key_prefix)
    .bind(&k.scopes)
    .fetch_one(db)
    .await?;
    Ok(row)
}

/// Look up an active (non-revoked) key by its hash.
pub async fn find_active_by_hash(db: &PgPool, key_hash: &str) -> AppResult<Option<ApiKey>> {
    let row = sqlx::query_as::<_, ApiKey>(
        "SELECT * FROM api_keys WHERE key_hash = $1 AND revoked_at IS NULL",
    )
    .bind(key_hash)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

pub async fn touch_used(db: &PgPool, id: Uuid) -> AppResult<()> {
    sqlx::query("UPDATE api_keys SET last_used_at = $2 WHERE id = $1")
        .bind(id)
        .bind(Utc::now())
        .execute(db)
        .await?;
    Ok(())
}

pub async fn list_for_custodian(db: &PgPool, custodian_id: Uuid) -> AppResult<Vec<ApiKey>> {
    let rows = sqlx::query_as::<_, ApiKey>(
        "SELECT * FROM api_keys WHERE custodian_id = $1 ORDER BY created_at DESC",
    )
    .bind(custodian_id)
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn revoke(db: &PgPool, id: Uuid) -> AppResult<()> {
    sqlx::query("UPDATE api_keys SET revoked_at = $2 WHERE id = $1 AND revoked_at IS NULL")
        .bind(id)
        .bind(Utc::now())
        .execute(db)
        .await?;
    Ok(())
}
