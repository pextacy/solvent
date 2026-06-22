//! Shared application state, cloned cheaply into every handler and worker.

use std::sync::Arc;

use sqlx::PgPool;

use crate::config::Config;
use crate::stellar::StellarClient;

/// Handle to everything the request/worker layer needs: the config, the database
/// pool, and the Stellar client. `Arc` so cloning into each axum handler is cheap.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    db: PgPool,
    stellar: StellarClient,
}

impl AppState {
    pub fn new(config: Config, db: PgPool, stellar: StellarClient) -> Self {
        Self(Arc::new(Inner { config, db, stellar }))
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
}
