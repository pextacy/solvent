//! Postgres connection pool and migrations.

use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::{Executor, PgPool};

/// Build the pool and apply embedded migrations. Fails fast if the database is
/// unreachable, so a broken connection string surfaces at startup.
pub async fn connect(database_url: &str, max_connections: u32) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        // Keep one warm connection so the first request after an idle period does
        // not pay full cold-connect latency.
        .min_connections(1)
        // Bound how long a caller waits for a connection before erroring, instead
        // of hanging forever when the pool is exhausted or the DB is unreachable.
        .acquire_timeout(Duration::from_secs(10))
        // Neon's serverless Postgres drops idle connections; reap ours proactively
        // so we don't hand out a connection the server has already closed.
        .idle_timeout(Duration::from_secs(300))
        // Cap absolute connection age so connections are periodically recycled.
        .max_lifetime(Duration::from_secs(1800))
        // Bound any single statement so one pathological query cannot pin a pooled
        // connection (there are only a handful) indefinitely. Generous enough for
        // the largest legitimate write — the bulk Merkle-node insert on a big
        // ledger commit — but a backstop against a runaway query.
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                conn.execute("SET statement_timeout = '60s'").await?;
                Ok(())
            })
        })
        .connect(database_url)
        .await
        .context("connecting to Postgres (DATABASE_URL)")?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("applying database migrations")?;

    Ok(pool)
}
