//! Process configuration, read from the environment once at startup.
//!
//! Every required value is validated here so a misconfiguration fails fast with a
//! clear message instead of surfacing as a confusing runtime error later. Secrets
//! (the admin key, the database URL) live only in the environment, never in code.

use std::time::Duration;

use anyhow::{anyhow, Context, Result};

/// Fully-resolved configuration shared (immutably) across the process.
#[derive(Clone, Debug)]
pub struct Config {
    pub bind_addr: String,
    pub cors_allow_origins: Vec<String>,
    pub database_url: String,
    pub database_max_connections: u32,
    pub admin_api_key: String,
    pub stellar: StellarConfig,
    pub prover: ProverConfig,
    pub workers: WorkerConfig,
}

/// Stellar / Soroban network endpoints and CLI location.
#[derive(Clone, Debug)]
pub struct StellarConfig {
    pub network: String,
    // Reserved for a future direct-RPC client; reads currently go through the CLI.
    #[allow(dead_code)]
    pub rpc_url: String,
    #[allow(dead_code)]
    pub network_passphrase: String,
    pub horizon_url: String,
    pub cli: String,
}

/// Where the prover worker finds the host binary and stages work.
#[derive(Clone, Debug)]
pub struct ProverConfig {
    pub host_bin: String,
    pub work_dir: String,
}

/// Background worker cadences. A zero interval disables the worker.
#[derive(Clone, Debug)]
pub struct WorkerConfig {
    pub indexer_interval: Option<Duration>,
    pub reserve_monitor_interval: Option<Duration>,
    pub scheduler_interval: Option<Duration>,
}

impl Config {
    /// Load and validate configuration from the environment.
    pub fn from_env() -> Result<Self> {
        let admin_api_key = require("ADMIN_API_KEY")?;
        if admin_api_key.len() < 16 {
            return Err(anyhow!(
                "ADMIN_API_KEY must be at least 16 characters; use a long random secret"
            ));
        }

        Ok(Self {
            bind_addr: optional("BIND_ADDR", "0.0.0.0:8080"),
            cors_allow_origins: csv(&optional("CORS_ALLOW_ORIGINS", "*")),
            database_url: require("DATABASE_URL")?,
            database_max_connections: parse_u32("DATABASE_MAX_CONNECTIONS", 10)?,
            admin_api_key,
            stellar: StellarConfig {
                network: optional("STELLAR_NETWORK", "testnet"),
                rpc_url: optional("STELLAR_RPC_URL", "https://soroban-testnet.stellar.org"),
                network_passphrase: optional(
                    "STELLAR_NETWORK_PASSPHRASE",
                    "Test SDF Network ; September 2015",
                ),
                horizon_url: optional("HORIZON_URL", "https://horizon-testnet.stellar.org"),
                cli: optional("STELLAR_CLI", "stellar"),
            },
            prover: ProverConfig {
                host_bin: optional("SOLVENT_HOST_BIN", "../host/target/release/solvent"),
                work_dir: optional("PROVER_WORK_DIR", "/tmp/solvent-prover"),
            },
            workers: WorkerConfig {
                indexer_interval: interval("INDEXER_INTERVAL_SECS", 30)?,
                reserve_monitor_interval: interval("RESERVE_MONITOR_INTERVAL_SECS", 300)?,
                scheduler_interval: interval("SCHEDULER_INTERVAL_SECS", 60)?,
            },
        })
    }
}

fn require(key: &str) -> Result<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| anyhow!("required environment variable {key} is not set"))
}

fn optional(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn parse_u32(key: &str, default: u32) -> Result<u32> {
    match std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => v.trim().parse().with_context(|| format!("{key} must be a positive integer")),
        None => Ok(default),
    }
}

/// Parse a "_SECS" worker interval; `0` disables the worker (returns `None`).
fn interval(key: &str, default_secs: u64) -> Result<Option<Duration>> {
    let secs = match std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => v.trim().parse::<u64>().with_context(|| format!("{key} must be a non-negative integer"))?,
        None => default_secs,
    };
    Ok(if secs == 0 { None } else { Some(Duration::from_secs(secs)) })
}

fn csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}
