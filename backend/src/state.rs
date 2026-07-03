//! Shared application state, cloned cheaply into every handler and worker.

use std::sync::Arc;

use sqlx::PgPool;

use crate::config::Config;
use crate::stellar::StellarClient;
use crate::usage::UsageMeter;

/// Handle to everything the request/worker layer needs: the config, the database
/// pool, the Stellar client, and the in-memory usage meter. `Arc` so cloning into
/// each axum handler is cheap.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    db: PgPool,
    stellar: StellarClient,
    usage: UsageMeter,
}

impl AppState {
    pub fn new(config: Config, db: PgPool, stellar: StellarClient) -> Self {
        Self(Arc::new(Inner {
            config,
            db,
            stellar,
            usage: UsageMeter::new(),
        }))
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    pub fn db(&self) -> &PgPool {
        &self.0.db
    }

    pub fn stellar(&self) -> &StellarClient {
        &self.0.stellar
    }

    /// The process-local API usage meter (drained periodically by the usage-flush
    /// worker into the durable rollup table).
    pub fn usage(&self) -> &UsageMeter {
        &self.0.usage
    }
}
