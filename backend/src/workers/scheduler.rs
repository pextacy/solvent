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

    // Compute the next fire time first; advance the schedule regardless of whether
    // we enqueue, so a transient skip does not wedge it.
    let next = next_fire_opt(&schedule.cron, now);

    let Some(custodian) = db::custodians::find_by_id(state.db(), schedule.custodian_id).await? else {
        db::schedules::mark_fired(state.db(), schedule.id, now, next).await?;
        return Ok(());
    };

    if custodian.paused {
        tracing::info!(custodian = %custodian.slug, "scheduler: custodian paused, skipping");
        db::schedules::mark_fired(state.db(), schedule.id, now, next).await?;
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
            let run = db::proof_runs::enqueue(state.db(), custodian.id, ledger.id, "scheduled").await?;
            tracing::info!(custodian = %custodian.slug, run = %run.id, "scheduler: enqueued proof run");
        }
        None => {
            tracing::warn!(custodian = %custodian.slug, "scheduler: no committed ledger to prove");
        }
    }

    db::schedules::mark_fired(state.db(), schedule.id, now, next).await?;
    Ok(())
}
