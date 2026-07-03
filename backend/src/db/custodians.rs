//! Custodian (tenant) persistence.

use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::models::Custodian;
use crate::error::AppResult;

/// Fields required to create a custodian.
pub struct NewCustodian {
    pub slug: String,
    pub name: String,
    pub network: String,
    pub contract_id: String,
    pub reserve_source_account: Option<String>,
    pub prover_account: Option<String>,
    pub stellar_source: Option<String>,
}

pub async fn create(db: &PgPool, c: NewCustodian) -> AppResult<Custodian> {
    let row = sqlx::query_as::<_, Custodian>(
        r#"
        INSERT INTO custodians
            (slug, name, network, contract_id, reserve_source_account, prover_account, stellar_source)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING *
        "#,
    )
    .bind(c.slug)
    .bind(c.name)
    .bind(c.network)
    .bind(c.contract_id)
    .bind(c.reserve_source_account)
    .bind(c.prover_account)
    .bind(c.stellar_source)
    .fetch_one(db)
    .await?;
    Ok(row)
}

pub async fn find_by_slug(db: &PgPool, slug: &str) -> AppResult<Option<Custodian>> {
    let row = sqlx::query_as::<_, Custodian>("SELECT * FROM custodians WHERE slug = $1")
        .bind(slug)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

pub async fn find_by_id(db: &PgPool, id: Uuid) -> AppResult<Option<Custodian>> {
    let row = sqlx::query_as::<_, Custodian>("SELECT * FROM custodians WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    Ok(row)
}

pub async fn list(db: &PgPool) -> AppResult<Vec<Custodian>> {
    let rows = sqlx::query_as::<_, Custodian>("SELECT * FROM custodians ORDER BY created_at DESC")
        .fetch_all(db)
        .await?;
    Ok(rows)
}

/// All custodians, used by background workers to iterate tenants.
pub async fn list_all(db: &PgPool) -> AppResult<Vec<Custodian>> {
    list(db).await
}

pub async fn set_paused(db: &PgPool, id: Uuid, paused: bool) -> AppResult<()> {
    sqlx::query("UPDATE custodians SET paused = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(paused)
        .execute(db)
        .await?;
    Ok(())
}

/// Set a custodian's subscription plan. The caller validates the plan name.
pub async fn set_plan(db: &PgPool, id: Uuid, plan: &str) -> AppResult<Custodian> {
    let row = sqlx::query_as::<_, Custodian>(
        "UPDATE custodians SET plan = $2, updated_at = now() WHERE id = $1 RETURNING *",
    )
    .bind(id)
    .bind(plan)
    .fetch_one(db)
    .await?;
    Ok(row)
}
