//! Background workers. Each runs on its own tokio task and is resilient: a pass
//! that errors is logged and retried on the next tick, never crashing the process.
//!
//! - **indexer** — mirror on-chain attestations into Postgres.
//! - **reserve_monitor** — snapshot live reserve balances.
//! - **scheduler** — enqueue re-attestation proof runs from cron schedules.
//! - **prover** — execute queued proof runs via the real host binary.

pub mod indexer;
pub mod prover;
pub mod reserve_monitor;
pub mod scheduler;

use std::time::Duration;

use tokio::time::{interval, MissedTickBehavior};

use crate::state::AppState;

/// Spawn every enabled worker. Returns immediately; the workers run until the
/// process exits. Interval-driven workers are gated by config (a `None` interval
/// disables them); the prover always runs, polling the queue.
pub fn spawn_all(state: AppState) {
    let cfg = state.config().workers.clone();

    if let Some(period) = cfg.indexer_interval {
        spawn_interval(state.clone(), period, "indexer", |s| async move {
            indexer::run_once(&s).await;
        });
    }

    if let Some(period) = cfg.reserve_monitor_interval {
        spawn_interval(state.clone(), period, "reserve_monitor", |s| async move {
            reserve_monitor::run_once(&s).await;
        });
    }

    if let Some(period) = cfg.scheduler_interval {
        spawn_interval(state.clone(), period, "scheduler", |s| async move {
            scheduler::run_once(&s).await;
        });
    }

    // Prover: drain the queue, then idle briefly between empty polls.
    tokio::spawn(async move {
        tracing::info!("worker prover started");
        loop {
            let processed = prover::run_once(&state).await;
            if !processed {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    });
}

/// Spawn a worker that runs `f` every `period`, logging that it started.
fn spawn_interval<F, Fut>(state: AppState, period: Duration, name: &'static str, f: F)
where
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    tokio::spawn(async move {
        tracing::info!(worker = name, period_secs = period.as_secs(), "worker started");
        let mut ticker = interval(period);
        // If a pass runs long, skip missed ticks rather than bursting to catch up.
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            f(state.clone()).await;
        }
    });
}
