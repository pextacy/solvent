//! Solvent backend — entry point.
//!
//! Boots configuration, the Postgres pool (running migrations), the Stellar
//! client, the background workers, and the HTTP API. Multi-tenant: each custodian
//! runs Solvent over its own book against its own deployed contract. The contract
//! remains the source of truth for every attestation and inclusion result.

mod api;
mod auth;
mod config;
mod cron_util;
mod db;
mod domain;
mod error;
mod state;
mod stellar;
mod workers;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::state::AppState;
use crate::stellar::StellarClient;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let config = Config::from_env().context("loading configuration")?;
    tracing::info!(
        network = %config.stellar.network,
        bind = %config.bind_addr,
        "solvent backend starting"
    );

    let db = db::pool::connect(&config.database_url, config.database_max_connections)
        .await
        .context("initializing database")?;

    let stellar = StellarClient::new(config.stellar.clone()).context("initializing Stellar client")?;

    let state = AppState::new(config.clone(), db, stellar);

    // Background workers run alongside the HTTP server.
    workers::spawn_all(state.clone());

    let app = api::router(state).layer(TraceLayer::new_for_http());

    let listener = TcpListener::bind(&config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "listening");

    axum::serve(listener, app)
        .await
        .context("serving HTTP")?;
    Ok(())
}

/// Structured logging. Honors `RUST_LOG`; defaults to info for the backend.
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("solvent_backend=info,tower_http=warn,sqlx=warn,info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
