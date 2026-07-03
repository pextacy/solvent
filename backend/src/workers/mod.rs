//! Background workers. Each runs on its own tokio task and is resilient: a pass
//! that errors is logged and retried on the next tick, never crashing the process.
//! Every worker watches a shutdown signal and exits its loop promptly so the
//! process can drain on Ctrl-C / SIGTERM.
//!
//! - **indexer** — mirror on-chain attestations into Postgres.
//! - **reserve_monitor** — snapshot live reserve balances.
//! - **scheduler** — enqueue re-attestation proof runs from cron schedules.
//! - **prover** — execute queued proof runs via the real host binary.

pub mod indexer;
pub mod prover;
pub mod reserve_monitor;
pub mod scheduler;
pub mod usage_flush;
pub mod webhook_dispatcher;

use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{interval, MissedTickBehavior};

use crate::state::AppState;
use crate::workers::prover::RunOutcome;

/// Margin added to the prover's per-run wall-clock cap to get the orphan-reap
/// threshold. A run still `running` longer than `cap + margin` is treated as
/// orphaned and reaped.
///
/// The threshold MUST exceed the prover's own per-run cap (`config.prover.timeout`,
/// set by `PROVER_TIMEOUT_SECS`): a run cannot be a true orphan until it has
/// outlived the timeout that would otherwise have failed it. With multiple
/// instances, an idle instance runs this reaper while a peer is mid-proof, so a
/// shorter threshold would flip the peer's legitimately in-flight run to `failed`.
/// Deriving it from the same configured cap keeps the two from ever drifting apart.
const PROVER_STUCK_MARGIN_SECS: i64 = 10 * 60;
/// How often the prover loop runs the orphaned-run reaper.
const REAP_EVERY: Duration = Duration::from_secs(60);
/// Idle poll interval when the queue is empty.
const PROVER_IDLE_SLEEP: Duration = Duration::from_secs(5);
/// Backoff bounds applied after a failed run so it cannot hot-loop.
const PROVER_BACKOFF_MIN: Duration = Duration::from_secs(2);
const PROVER_BACKOFF_MAX: Duration = Duration::from_secs(60);

/// Spawn every enabled worker, returning a [`JoinSet`] of their handles so the
/// caller can await graceful drain. Each task stops when `shutdown` flips to
/// `true`. Interval-driven workers are gated by config (a `None` interval disables
/// them); the prover always runs, polling the queue.
pub fn spawn_all(state: AppState, shutdown: watch::Receiver<bool>) -> JoinSet<()> {
    // Startup sanity check: warn loudly if the host binary the prover shells out to
    // is missing, so a misconfigured deploy is obvious in the logs rather than
    // surfacing only when the first proof run fails.
    let host_bin = &state.config().prover.host_bin;
    if !std::path::Path::new(host_bin).exists() {
        tracing::warn!(
            host_bin = %host_bin,
            "SOLVENT_HOST_BIN does not exist; proof runs will fail until it is built/configured"
        );
    }

    let cfg = state.config().workers.clone();
    let mut tasks = JoinSet::new();

    if let Some(period) = cfg.indexer_interval {
        spawn_interval(
            &mut tasks,
            state.clone(),
            shutdown.clone(),
            period,
            "indexer",
            |s| async move {
                indexer::run_once(&s).await;
            },
        );
    }

    if let Some(period) = cfg.reserve_monitor_interval {
        spawn_interval(
            &mut tasks,
            state.clone(),
            shutdown.clone(),
            period,
            "reserve_monitor",
            |s| async move {
                reserve_monitor::run_once(&s).await;
            },
        );
    }

    if let Some(period) = cfg.scheduler_interval {
        spawn_interval(
            &mut tasks,
            state.clone(),
            shutdown.clone(),
            period,
            "scheduler",
            |s| async move {
                scheduler::run_once(&s).await;
            },
        );
    }

    if let Some(period) = cfg.webhook_dispatcher_interval {
        spawn_interval(
            &mut tasks,
            state.clone(),
            shutdown.clone(),
            period,
            "webhook_dispatcher",
            |s| async move {
                webhook_dispatcher::run_once(&s).await;
            },
        );
    }

    if let Some(period) = cfg.usage_flush_interval {
        spawn_interval(
            &mut tasks,
            state.clone(),
            shutdown.clone(),
            period,
            "usage_flush",
            |s| async move {
                usage_flush::run_once(&s).await;
            },
        );
    }

    // Prover: drain the queue, reaping orphans and backing off on failure.
    let mut sd = shutdown;
    tasks.spawn(async move {
        tracing::info!("worker prover started");
        let mut last_reap = tokio::time::Instant::now();
        // Current backoff after a failure; reset on success/idle.
        let mut backoff = PROVER_BACKOFF_MIN;
        loop {
            if *sd.borrow() {
                break;
            }

            // Periodically reap runs stuck in `running` (a dead prover process).
            // Threshold tracks the configured per-run cap so a raised
            // PROVER_TIMEOUT_SECS never lets the reaper kill a legit in-flight proof.
            if last_reap.elapsed() >= REAP_EVERY {
                let stuck_after =
                    state.config().prover.timeout.as_secs() as i64 + PROVER_STUCK_MARGIN_SECS;
                match prover::reap_orphans(&state, stuck_after).await {
                    Ok(n) if n > 0 => tracing::warn!(reaped = n, "prover: reaped orphaned runs"),
                    Ok(_) => {}
                    Err(e) => tracing::error!(error = %e, "prover: reaper failed"),
                }
                last_reap = tokio::time::Instant::now();
            }

            let sleep = match prover::run_once(&state).await {
                RunOutcome::Succeeded => {
                    backoff = PROVER_BACKOFF_MIN;
                    Duration::ZERO // try the next queued run immediately
                }
                RunOutcome::Idle => {
                    backoff = PROVER_BACKOFF_MIN;
                    PROVER_IDLE_SLEEP
                }
                RunOutcome::Failed => {
                    // Bounded exponential backoff so a persistently-failing run (or
                    // a flapping DB) does not pin the CPU.
                    let this = backoff;
                    backoff = (backoff * 2).min(PROVER_BACKOFF_MAX);
                    this
                }
            };

            if sleep > Duration::ZERO {
                // Sleep, but wake immediately if shutdown is requested.
                tokio::select! {
                    _ = tokio::time::sleep(sleep) => {}
                    _ = sd.changed() => {}
                }
            }
        }
        tracing::info!("worker prover stopped");
    });

    tasks
}

/// Spawn a worker that runs `f` every `period`, stopping when `shutdown` flips.
fn spawn_interval<F, Fut>(
    tasks: &mut JoinSet<()>,
    state: AppState,
    mut shutdown: watch::Receiver<bool>,
    period: Duration,
    name: &'static str,
    f: F,
) where
    F: Fn(AppState) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    tasks.spawn(async move {
        tracing::info!(
            worker = name,
            period_secs = period.as_secs(),
            "worker started"
        );
        let mut ticker = interval(period);
        // If a pass runs long, skip missed ticks rather than bursting to catch up.
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    // Isolate each pass in a child task so a panic inside the pass is
                    // caught and logged here, and the worker loop survives to the next
                    // tick instead of silently dying until a full process restart.
                    let pass = tokio::spawn(f(state.clone()));
                    if let Err(e) = pass.await {
                        tracing::error!(worker = name, error = %e, "worker pass panicked; continuing");
                    }
                }
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
        tracing::info!(worker = name, "worker stopped");
    });
}
