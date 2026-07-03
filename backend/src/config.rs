//! Process configuration, read from the environment once at startup.
//!
//! Every required value is validated here so a misconfiguration fails fast with a
//! clear message instead of surfacing as a confusing runtime error later. Secrets
//! (the admin key, the database URL) live only in the environment, never in code.

use std::time::Duration;

use anyhow::{anyhow, Context, Result};

/// Fully-resolved configuration shared (immutably) across the process.
///
/// `Debug` is implemented by hand (not derived) so the two secret fields —
/// `admin_api_key` and `database_url` (which embeds the DB password) — are
/// redacted. Nothing logs the config today, but a future `?config` trace must not
/// leak credentials.
#[derive(Clone)]
pub struct Config {
    pub bind_addr: String,
    pub cors_allow_origins: Vec<String>,
    pub database_url: String,
    pub database_max_connections: u32,
    pub admin_api_key: String,
    /// Per-IP request budget per minute (fixed window). 0 disables rate limiting.
    pub rate_limit_per_min: u32,
    /// When true, derive the client IP for rate limiting from the
    /// `X-Forwarded-For` / `X-Real-IP` header instead of the TCP peer. Set this
    /// ONLY when the service sits behind a trusted proxy that sets the header —
    /// otherwise clients could spoof it to dodge the limiter. Default: off.
    pub trust_proxy_header: bool,
    /// Number of trusted proxy hops in front of the service. The client IP is the
    /// `X-Forwarded-For` entry this many positions from the RIGHT, because each
    /// trusted hop appends the address it saw. Counting from the left would trust a
    /// client-supplied value (proxies append, they do not prepend), letting a client
    /// mint a fresh limiter bucket per request by spoofing the header. Mirrors the
    /// web tier's `TRUSTED_PROXY_HOPS` (web/lib/ratelimit.ts). Only consulted when
    /// `trust_proxy_header` is on. Default: 1.
    pub trusted_proxy_hops: usize,
    /// Cap on requests served concurrently across the whole API (back-pressure).
    pub max_concurrent_requests: usize,
    /// Tighter cap on the unauthenticated routes that shell out to the `stellar`
    /// CLI, so they cannot exhaust the process table.
    pub max_concurrent_onchain: usize,
    pub stellar: StellarConfig,
    pub prover: ProverConfig,
    pub workers: WorkerConfig,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .field("cors_allow_origins", &self.cors_allow_origins)
            .field("database_url", &"<redacted>")
            .field("database_max_connections", &self.database_max_connections)
            .field("admin_api_key", &"<redacted>")
            .field("rate_limit_per_min", &self.rate_limit_per_min)
            .field("trust_proxy_header", &self.trust_proxy_header)
            .field("trusted_proxy_hops", &self.trusted_proxy_hops)
            .field("max_concurrent_requests", &self.max_concurrent_requests)
            .field("max_concurrent_onchain", &self.max_concurrent_onchain)
            .field("stellar", &self.stellar)
            .field("prover", &self.prover)
            .field("workers", &self.workers)
            .finish()
    }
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
    /// How long a single host `submit` (prove + on-chain) may run before it is
    /// killed. A local CPU proof of a large ledger, or a remote Bonsai run, can
    /// take well over the 1-hour default — raise `PROVER_TIMEOUT_SECS` for R3-scale
    /// proofs.
    pub timeout: Duration,
}

/// Background worker cadences. A zero interval disables the worker.
#[derive(Clone, Debug)]
pub struct WorkerConfig {
    pub indexer_interval: Option<Duration>,
    pub reserve_monitor_interval: Option<Duration>,
    pub scheduler_interval: Option<Duration>,
    pub webhook_dispatcher_interval: Option<Duration>,
    pub usage_flush_interval: Option<Duration>,
}

impl Config {
    /// Load and validate configuration from the environment.
    pub fn from_env() -> Result<Self> {
        let admin_api_key = require("ADMIN_API_KEY")?;
        if admin_api_key.len() < 32 {
            return Err(anyhow!(
                "ADMIN_API_KEY must be at least 32 characters; use a long random secret \
                 (e.g. `openssl rand -hex 32`)"
            ));
        }
        // The shipped `.env.example` value is long enough to pass the length check,
        // so reject obvious placeholders outright — a misconfigured deploy must fail
        // fast rather than boot with a guessable admin secret.
        if is_placeholder_secret(&admin_api_key) {
            return Err(anyhow!(
                "ADMIN_API_KEY is still a placeholder; set a real long random secret"
            ));
        }

        Ok(Self {
            // Default to loopback: a bare deploy is not exposed to the network.
            // Behind a reverse proxy, set BIND_ADDR=0.0.0.0:8080 explicitly.
            bind_addr: optional("BIND_ADDR", "127.0.0.1:8080"),
            // Default to NO allowed origins (deny cross-origin). Set
            // CORS_ALLOW_ORIGINS to an explicit list, or `*` to allow any.
            cors_allow_origins: csv(&optional("CORS_ALLOW_ORIGINS", "")),
            database_url: require("DATABASE_URL")?,
            database_max_connections: parse_u32("DATABASE_MAX_CONNECTIONS", 10)?,
            admin_api_key,
            rate_limit_per_min: parse_u32("RATE_LIMIT_PER_MIN", 120)?,
            trust_proxy_header: parse_bool("TRUST_PROXY_HEADER", false)?,
            // At least 1: with the header trusted there is always one appending hop.
            trusted_proxy_hops: parse_usize("TRUSTED_PROXY_HOPS", 1)?.max(1),
            max_concurrent_requests: parse_usize("MAX_CONCURRENT_REQUESTS", 256)?,
            max_concurrent_onchain: parse_usize("MAX_CONCURRENT_ONCHAIN", 8)?,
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
                // Floor at 60s so a misconfigured tiny value can't time out every
                // proof instantly; default 1 hour.
                timeout: Duration::from_secs(parse_u32("PROVER_TIMEOUT_SECS", 3600)?.max(60) as u64),
            },
            workers: WorkerConfig {
                indexer_interval: interval("INDEXER_INTERVAL_SECS", 30)?,
                reserve_monitor_interval: interval("RESERVE_MONITOR_INTERVAL_SECS", 300)?,
                scheduler_interval: interval("SCHEDULER_INTERVAL_SECS", 60)?,
                webhook_dispatcher_interval: interval("WEBHOOK_DISPATCHER_INTERVAL_SECS", 60)?,
                usage_flush_interval: interval("USAGE_FLUSH_INTERVAL_SECS", 60)?,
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
        Some(v) => v
            .trim()
            .parse()
            .with_context(|| format!("{key} must be a positive integer")),
        None => Ok(default),
    }
}

fn parse_usize(key: &str, default: usize) -> Result<usize> {
    match std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => v
            .trim()
            .parse()
            .with_context(|| format!("{key} must be a positive integer")),
        None => Ok(default),
    }
}

fn parse_bool(key: &str, default: bool) -> Result<bool> {
    match std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            other => Err(anyhow!(
                "{key} must be a boolean (true/false), got {other:?}"
            )),
        },
        None => Ok(default),
    }
}

/// Parse a "_SECS" worker interval; `0` disables the worker (returns `None`).
fn interval(key: &str, default_secs: u64) -> Result<Option<Duration>> {
    let secs = match std::env::var(key).ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => v
            .trim()
            .parse::<u64>()
            .with_context(|| format!("{key} must be a non-negative integer"))?,
        None => default_secs,
    };
    Ok(if secs == 0 {
        None
    } else {
        Some(Duration::from_secs(secs))
    })
}

fn csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

/// Whether a secret looks like an unedited placeholder rather than a real value.
/// Matched case-insensitively against common template markers.
fn is_placeholder_secret(v: &str) -> bool {
    const MARKERS: [&str; 6] = [
        "change-me",
        "changeme",
        "change_me",
        "placeholder",
        "example",
        "your-secret",
    ];
    let low = v.to_ascii_lowercase();
    MARKERS.iter().any(|m| low.contains(m))
}

#[cfg(test)]
mod tests {
    use super::is_placeholder_secret;

    #[test]
    fn rejects_the_shipped_example_value() {
        assert!(is_placeholder_secret("change-me-to-a-long-random-secret"));
        assert!(is_placeholder_secret("CHANGEME-please"));
        assert!(is_placeholder_secret("placeholder-key-0000"));
    }

    #[test]
    fn accepts_a_real_random_value() {
        assert!(!is_placeholder_secret("k7Jq2pX9fR4vL1nB8sT0wZ6yH3cM5dG"));
    }
}
