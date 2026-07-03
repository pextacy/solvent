//! Webhook management (premium monitoring tier).
//!
//! Operator-authenticated CRUD over a custodian's webhook endpoints, plus a
//! delivery log. The dispatcher worker ([`crate::workers::webhook_dispatcher`])
//! fires a signed POST to every active endpoint whenever the custodian's
//! solvency-alert status transitions. The signing secret is returned exactly
//! once at creation, mirroring how API-key tokens are issued.

use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::Utc;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::api::custodian_or_404;
use crate::api::dto::CreateWebhookRequest;
use crate::auth::api_key::SCOPE_OPERATOR;
use crate::auth::Principal;
use crate::db;
use crate::domain::models::{WebhookDelivery, WebhookEndpoint};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Signing-secret prefix, so the value is recognizable as a Solvent webhook secret.
const SECRET_PREFIX: &str = "whsec_";

#[derive(Debug, Deserialize)]
pub struct LogQuery {
    pub limit: Option<i64>,
}

/// `POST /v1/custodians/:slug/webhooks`
///
/// Register an endpoint. Returns the stored record plus the signing `secret`
/// **once** — it is never returned again, so the operator must record it now.
pub async fn create(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<CreateWebhookRequest>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let url = req.validate()?;

    // Enforce the plan's webhook-endpoint quota before creating another one.
    if let Some(limit) = crate::domain::plan::webhook_endpoint_limit(&custodian.plan) {
        let existing = db::webhooks::list_endpoints(state.db(), custodian.id)
            .await?
            .len();
        if existing >= limit {
            return Err(AppError::PlanLimit(format!(
                "the '{}' plan allows {} webhook endpoint{}; upgrade the plan to add more",
                custodian.plan,
                limit,
                if limit == 1 { "" } else { "s" }
            )));
        }
    }

    let secret = generate_secret();
    let endpoint = db::webhooks::add_endpoint(
        state.db(),
        custodian.id,
        &url,
        &secret,
        req.description.as_deref(),
    )
    .await?;

    // Return the secret exactly once, alongside the (secret-redacted) record.
    Ok(Json(json!({
        "endpoint": endpoint,
        "secret": secret,
        "signatureHeader": crate::domain::webhook::SIGNATURE_HEADER,
        "note": "Store this secret now — it is shown only once. Verify each delivery \
                 by recomputing HMAC-SHA256(secret, raw_request_body) and comparing it \
                 to the signature header (value is 'sha256=<hex>').",
    })))
}

/// `GET /v1/custodians/:slug/webhooks`
pub async fn list(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Vec<WebhookEndpoint>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    Ok(Json(
        db::webhooks::list_endpoints(state.db(), custodian.id).await?,
    ))
}

/// `DELETE /v1/custodians/:slug/webhooks/:id`
pub async fn remove(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, id)): Path<(String, Uuid)>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let removed = db::webhooks::remove_endpoint(state.db(), custodian.id, id).await?;
    if removed == 0 {
        return Err(AppError::NotFound("webhook endpoint".into()));
    }
    Ok(Json(json!({ "removed": id })))
}

/// `POST /v1/custodians/:slug/webhooks/:id/test`
///
/// Send a signed `webhook.test` event to one endpoint immediately and report the
/// result, so an operator can verify their receiver is wired correctly without
/// waiting for a real solvency-status transition. The attempt is logged like any
/// other delivery.
pub async fn test(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, id)): Path<(String, Uuid)>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let endpoint = db::webhooks::get_endpoint_for(state.db(), custodian.id, id)
        .await?
        .ok_or_else(|| AppError::NotFound("webhook endpoint".into()))?;

    let now = Utc::now().timestamp();
    let payload = json!({
        "type": "webhook.test",
        "custodian": custodian.slug,
        "message": "This is a test delivery from Solvent. If you received and verified \
                    its signature, your endpoint is wired correctly.",
        "emittedAtUnix": now,
    });
    // Log the attempt as a delivery row, then deliver synchronously for instant
    // feedback.
    let delivery = db::webhooks::enqueue_delivery(
        state.db(),
        endpoint.id,
        custodian.id,
        "webhook.test",
        &payload,
    )
    .await?;

    let body = serde_json::to_vec(&payload).map_err(|e| AppError::Internal(e.into()))?;
    let client = crate::domain::webhook::delivery_client(Duration::from_secs(10))
        .map_err(|e| AppError::Internal(e.into()))?;
    let outcome = crate::domain::webhook::post_signed(
        &client,
        &endpoint.url,
        &endpoint.secret,
        "webhook.test",
        &delivery.id.to_string(),
        body,
    )
    .await;

    if outcome.ok {
        let code = outcome.status.map(|s| s as i32).unwrap_or(0);
        let _ = db::webhooks::mark_delivered(state.db(), delivery.id, code).await;
        let _ = db::webhooks::touch_endpoint_used(state.db(), endpoint.id).await;
    } else {
        // Don't schedule an automatic retry for a manual test — record it and stop.
        let _ = db::webhooks::mark_failed(
            state.db(),
            delivery.id,
            outcome.status.map(|s| s as i32),
            outcome.error.as_deref().unwrap_or("delivery failed"),
            Utc::now() + chrono::Duration::days(3650),
        )
        .await;
    }

    Ok(Json(json!({
        "delivered": outcome.ok,
        "responseStatus": outcome.status,
        "error": outcome.error,
        "deliveryId": delivery.id,
    })))
}

/// `GET /v1/custodians/:slug/webhooks/deliveries`
pub async fn deliveries(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Query(q): Query<LogQuery>,
) -> AppResult<Json<Vec<WebhookDelivery>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    Ok(Json(
        db::webhooks::delivery_log(state.db(), custodian.id, limit).await?,
    ))
}

/// Generate a random signing secret (`whsec_` + 32 hex-encoded random bytes).
fn generate_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    format!("{SECRET_PREFIX}{}", hex::encode(bytes))
}
