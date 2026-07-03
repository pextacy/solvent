//! Re-attestation scheduler.
//!
//! Evaluates due schedules and enqueues a proof run for each, then advances the
//! schedule to its next cron fire time. Paused custodians are skipped. The prover
//! worker performs the actual proving and submission.

use chrono::Utc;

use crate::cron_util::next_fire_opt;
use crate::db;
use crate::state::AppState;

pub async fn run_once(state: &AppState) {
    let now = Utc::now();
    let due = match db::schedules::due(state.db(), now).await {
        Ok(d) => d,
        Err(e) => {
            tracing::error!(error = %e, "scheduler: failed to query due schedules");
            return;
        }
    };

    for schedule in due {
        if let Err(e) = fire(state, &schedule).await {
            tracing::warn!(schedule = %schedule.id, error = %e, "scheduler: failed to fire");
        }
    }
}

async fn fire(state: &AppState, schedule: &crate::domain::models::Schedule) -> anyhow::Result<()> {
    let now = Utc::now();

    // Compute the next fire time first; the schedule is advanced as part of the
    // claim below, so a transient skip (paused, no ledger) does not wedge it.
    let next = next_fire_opt(&schedule.cron, now);

    // `due()` only returns rows with a non-null next_run_at; treat a null here as
    // already handled by another instance.
    let Some(expected) = schedule.next_run_at else {
        return Ok(());
    };

    // Atomically claim this fire. With multiple scheduler instances running, every
    // instance sees the same due set but exactly one wins this compare-and-swap;
    // the losers return early and never enqueue, so the schedule fires once.
    if !db::schedules::claim_due(state.db(), schedule.id, expected, now, next).await? {
        return Ok(());
    }

    // From here on this instance owns the fire (the schedule is already advanced).
    let Some(custodian) = db::custodians::find_by_id(state.db(), schedule.custodian_id).await?
    else {
        return Ok(());
    };

    if custodian.paused {
        tracing::info!(custodian = %custodian.slug, "scheduler: custodian paused, skipping");
        return Ok(());
    }

    // Choose the ledger to prove: the schedule's pinned one, else latest committed.
    let ledger = match schedule.ledger_id {
        Some(id) => db::ledgers::find(state.db(), id)
            .await?
            .filter(|l| l.custodian_id == custodian.id && l.status == "committed"),
        None => db::ledgers::latest_committed(state.db(), custodian.id).await?,
    };

    match ledger {
        Some(ledger) => {
            let run =
                db::proof_runs::enqueue(state.db(), custodian.id, ledger.id, "scheduled").await?;
            tracing::info!(custodian = %custodian.slug, run = %run.id, "scheduler: enqueued proof run");
        }
        None => {
            tracing::warn!(custodian = %custodian.slug, "scheduler: no committed ledger to prove");
        }
    }

    Ok(())
}
