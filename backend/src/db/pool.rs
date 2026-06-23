//! Postgres connection pool and migrations.

use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

/// Build the pool and apply embedded migrations. Fails fast if the database is
/// unreachable, so a broken connection string surfaces at startup.
pub async fn connect(database_url: &str, max_connections: u32) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(database_url)
        .await
        .context("connecting to Postgres (DATABASE_URL)")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("applying database migrations")?;

    Ok(pool)
}
