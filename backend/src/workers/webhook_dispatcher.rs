//! Webhook dispatcher (premium monitoring tier).
//!
//! Each tick does two things:
//!  1. **Detect transitions.** For every custodian, recompute the solvency-alert
//!     report (the same [`crate::domain::alerts`] computation behind the public
//!     `/alerts` read). If its fingerprint differs from the last-observed state, a
//!     signed delivery is enqueued to every active endpoint and the state is
//!     advanced. The first observation seeds the state silently (no firing on
//!     registration) — webhooks deliver *events*, and current state is always
//!     available via the pull endpoint.
//!  2. **Deliver due work.** Attempt every delivery that is pending/failed, under
//!     the attempt ceiling, and past its backoff. Delivery is at-least-once with
//!     bounded exponential backoff; the per-row log records each attempt.
//!
//! Every payload is HMAC-SHA256 signed with the endpoint's secret so a receiver
//! can verify authenticity. Targets are validated to public HTTPS at registration.

use std::sync::OnceLock;
use std::time::Duration;

use chrono::Utc;
use serde_json::json;

use crate::db;
use crate::domain::alerts;
use crate::domain::models::WebhookDelivery;
use crate::domain::webhook;
use crate::state::AppState;

/// Stop retrying a delivery after this many attempts.
const MAX_ATTEMPTS: i32 = 6;
/// How many due deliveries to attempt per tick.
const DELIVER_BATCH: i64 = 100;
/// Base retry backoff; doubles per attempt up to the cap.
const BACKOFF_BASE_SECS: i64 = 30;
const BACKOFF_CAP_SECS: i64 = 3600;
/// Per-delivery HTTP timeout.
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn run_once(state: &AppState) {
    let custodians = match db::custodians::list_all(state.db()).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "webhook dispatcher: failed to list custodians");
            return;
        }
    };

    for custodian in &custodians {
        if let Err(e) = detect_and_enqueue(state, custodian).await {
            tracing::warn!(custodian = %custodian.slug, error = %e, "webhook dispatcher: transition check failed");
        }
    }

    if let Err(e) = deliver_due(state).await {
        tracing::warn!(error = %e, "webhook dispatcher: delivery pass failed");
    }
}

/// Recompute the alert report for a custodian and enqueue deliveries on a
/// transition. Seeds state silently on first observation.
async fn detect_and_enqueue(
    state: &AppState,
    custodian: &crate::domain::models::Custodian,
) -> anyhow::Result<()> {
    // Skip custodians with no active webhook endpoints entirely. Without a sink,
    // transition detection and its alert-state bookkeeping do nothing, so this one
    // cheap indexed lookup avoids the three per-custodian reads below (latest
    // attestation, snapshot history, alert state) for every tenant that never
    // registered a webhook — the common free-tier case. When a custodian later adds
    // an endpoint, the next tick seeds its state silently (no fire on first
    // observation), which is exactly the intended registration behavior.
    let endpoints = db::webhooks::active_endpoints(state.db(), custodian.id).await?;
    if endpoints.is_empty() {
        return Ok(());
    }

    let attestation = db::attestations::latest(state.db(), custodian.id).await?;
    let snaps = db::reserves::snapshot_history(state.db(), custodian.id, 2).await?;
    let now = Utc::now().timestamp();
    let report = alerts::compute(attestation.as_ref(), &snaps, now);
    let fingerprint = report.fingerprint();

    let prev = db::webhooks::get_alert_state(state.db(), custodian.id).await?;
    match prev {
        // First observation: record state without firing.
        None => {
            db::webhooks::upsert_alert_state(
                state.db(),
                custodian.id,
                &report.status,
                &fingerprint,
            )
            .await?;
        }
        Some(prev) if prev.fingerprint != fingerprint => {
            let payload = json!({
                "type": "solvency.alert",
                "custodian": custodian.slug,
                "status": report.status,
                "previousStatus": prev.status,
                "alerts": report.alerts,
                "attestationAgeSeconds": report.attestation_age_seconds,
                "emittedAtUnix": now,
            });
            for ep in &endpoints {
                db::webhooks::enqueue_delivery(
                    state.db(),
                    ep.id,
                    custodian.id,
                    "solvency.alert",
                    &payload,
                )
                .await?;
            }
            tracing::info!(
                custodian = %custodian.slug,
                from = %prev.status,
                to = %report.status,
                endpoints = endpoints.len(),
                "webhook dispatcher: status transition, deliveries enqueued"
            );
            db::webhooks::upsert_alert_state(
                state.db(),
                custodian.id,
                &report.status,
                &fingerprint,
            )
            .await?;
        }
        // No change.
        Some(_) => {}
    }
    Ok(())
}

/// Shared delivery client, built once and reused across ticks so retries to the
/// same endpoint keep their TCP+TLS keep-alive connections instead of paying a
/// fresh handshake every 60s. The dispatcher is a single background task, so the
/// init race is benign (a losing racer just drops its spare client).
static DELIVERY_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn delivery_client() -> anyhow::Result<&'static reqwest::Client> {
    if let Some(c) = DELIVERY_CLIENT.get() {
        return Ok(c);
    }
    let c = webhook::delivery_client(HTTP_TIMEOUT)?;
    Ok(DELIVERY_CLIENT.get_or_init(move || c))
}

/// Attempt every due delivery once, recording the outcome.
async fn deliver_due(state: &AppState) -> anyhow::Result<()> {
    let due = db::webhooks::due_deliveries(state.db(), MAX_ATTEMPTS, DELIVER_BATCH).await?;
    if due.is_empty() {
        return Ok(());
    }

    let client = delivery_client()?;

    for d in due {
        deliver_one(state, client, &d).await;
    }
    Ok(())
}

async fn deliver_one(state: &AppState, client: &reqwest::Client, d: &WebhookDelivery) {
    let endpoint = match db::webhooks::get_endpoint(state.db(), d.endpoint_id).await {
        Ok(Some(e)) => e,
        // Endpoint deleted (its deliveries cascade away) or a transient read error;
        // skip — a still-present row will be retried next tick.
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(delivery = %d.id, error = %e, "webhook: endpoint lookup failed");
            return;
        }
    };

    // Sign the EXACT bytes we transmit, so the receiver verifies over the raw body.
    let body = match serde_json::to_vec(&d.payload) {
        Ok(b) => b,
        Err(e) => {
            let next = backoff_next(d.attempts);
            let _ = db::webhooks::mark_failed(
                state.db(),
                d.id,
                None,
                &format!("payload serialize: {e}"),
                next,
            )
            .await;
            return;
        }
    };
    let outcome = webhook::post_signed(
        client,
        &endpoint.url,
        &endpoint.secret,
        &d.event_type,
        &d.id.to_string(),
        body,
    )
    .await;

    if outcome.ok {
        let code = outcome.status.map(|s| s as i32).unwrap_or(0);
        let _ = db::webhooks::mark_delivered(state.db(), d.id, code).await;
        let _ = db::webhooks::touch_endpoint_used(state.db(), endpoint.id).await;
    } else {
        let next = backoff_next(d.attempts);
        let _ = db::webhooks::mark_failed(
            state.db(),
            d.id,
            outcome.status.map(|s| s as i32),
            outcome.error.as_deref().unwrap_or("delivery failed"),
            next,
        )
        .await;
    }
}

/// Next retry time for a delivery that has already made `attempts` attempts:
/// exponential backoff `base * 2^attempts`, capped.
fn backoff_next(attempts: i32) -> chrono::DateTime<Utc> {
    let shift = attempts.clamp(0, 16) as u32;
    let secs = BACKOFF_BASE_SECS
        .saturating_mul(1i64 << shift)
        .min(BACKOFF_CAP_SECS);
    Utc::now() + chrono::Duration::seconds(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        let now = Utc::now();
        let d0 = (backoff_next(0) - now).num_seconds();
        let d1 = (backoff_next(1) - now).num_seconds();
        let d2 = (backoff_next(2) - now).num_seconds();
        // ~30, ~60, ~120 (allow a second of slack for clock movement).
        assert!((29..=31).contains(&d0), "d0 = {d0}");
        assert!((59..=61).contains(&d1), "d1 = {d1}");
        assert!((119..=121).contains(&d2), "d2 = {d2}");
        // Far-out attempt count is capped, never overflows.
        let dcap = (backoff_next(40) - now).num_seconds();
        assert!((BACKOFF_CAP_SECS - 1..=BACKOFF_CAP_SECS + 1).contains(&dcap));
    }
}
