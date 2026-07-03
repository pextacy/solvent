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
mod usage;
mod workers;

use std::net::SocketAddr;

use anyhow::{Context, Result};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::state::AppState;
use crate::stellar::StellarClient;

#[tokio::main]
async fn main() -> Result<()> {
    // Load a local .env (if present) into the process environment before anything
    // reads it, so `RUST_LOG` and every config var can live in a .env file. Values
    // already set in the real environment take precedence. Absence of a .env is not
    // an error (production sets real env vars).
    let _ = dotenvy::dotenv();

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

    let stellar =
        StellarClient::new(config.stellar.clone()).context("initializing Stellar client")?;

    let state = AppState::new(config.clone(), db, stellar);

    // Shutdown signal shared between the server and the workers. Flipping it to
    // `true` tells every worker loop to drain and exit.
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // Background workers run alongside the HTTP server. Keep their handles so we
    // can await their drain after the server stops.
    let mut workers = workers::spawn_all(state.clone(), shutdown_rx);

    let app = api::router(state).layer(TraceLayer::new_for_http());

    let listener = TcpListener::bind(&config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "listening");

    // `ConnectInfo` is required by the per-IP rate-limit middleware.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("serving HTTP")?;

    // Server has stopped accepting; tell workers to drain and wait briefly.
    tracing::info!("shutting down; draining workers");
    let _ = shutdown_tx.send(true);
    let drain = async { while workers.join_next().await.is_some() {} };
    if tokio::time::timeout(std::time::Duration::from_secs(30), drain)
        .await
        .is_err()
    {
        tracing::warn!("workers did not drain within 30s; exiting anyway");
    }
    tracing::info!("solvent backend stopped");
    Ok(())
}

/// Resolve when the process receives Ctrl-C or (on Unix) SIGTERM.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received");
}

/// Structured logging. Honors `RUST_LOG`; defaults to info for the backend.
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("solvent_backend=info,tower_http=warn,sqlx=warn,info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
