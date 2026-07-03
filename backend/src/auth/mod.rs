//! Authentication: a bearer-token extractor that resolves the caller to a
//! `Principal`, plus authorization helpers handlers use to gate access.
//!
//! Two principal kinds:
//! - the global **admin**, authenticated by the `ADMIN_API_KEY` env secret, which
//!   can create custodians and issue keys; and
//! - a per-custodian **API key**, scoped to `read`/`operator`/`admin` and bound to
//!   exactly one custodian.

pub mod api_key;

use axum::async_trait;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

/// Minimum age (seconds) of a key's recorded `last_used_at` before the extractor
/// rewrites it. Debounces the per-request touch off the hot path (see
/// `from_request_parts`).
const LAST_USED_DEBOUNCE_SECS: i64 = 60;

/// The authenticated caller for a request.
#[derive(Debug, Clone)]
pub struct Principal {
    pub kind: PrincipalKind,
    pub scopes: Vec<String>,
    /// The custodian this principal is bound to (`None` for the global admin).
    pub custodian_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PrincipalKind {
    /// The global admin (the `ADMIN_API_KEY`).
    Admin,
    /// A per-custodian API key (by its row id).
    ApiKey(Uuid),
}

impl Principal {
    /// Require global-admin authority (custodian + key management).
    pub fn require_admin(&self) -> Result<(), AppError> {
        match self.kind {
            PrincipalKind::Admin => Ok(()),
            _ => Err(AppError::Forbidden),
        }
    }

    /// Require that the caller may act on `custodian_id` at `scope`. The global
    /// admin always passes; an API key must be bound to that custodian and hold a
    /// scope that satisfies `scope`.
    pub fn require_custodian_scope(&self, custodian_id: Uuid, scope: &str) -> Result<(), AppError> {
        if self.kind == PrincipalKind::Admin {
            return Ok(());
        }
        let bound = self.custodian_id == Some(custodian_id);
        if bound && api_key::scope_satisfies(&self.scopes, scope) {
            Ok(())
        } else {
            Err(AppError::Forbidden)
        }
    }
}

/// Extractor that authenticates the bearer token on the request. A missing or
/// invalid token yields `401`. Authorization (scope/custodian) is checked by the
/// handler via the `Principal` methods, because it depends on the route's target.
#[async_trait]
impl FromRequestParts<AppState> for Principal {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(parts).ok_or(AppError::Unauthorized)?;

        // The global admin secret is matched on the SHA-256 of the token, compared
        // in constant time so neither the secret nor its hash leaks via timing.
        let admin_hash = api_key::hash(state.config().admin_api_key.as_str());
        let presented = api_key::hash(&token);
        if api_key::ct_eq(&presented, &admin_hash) {
            return Ok(Principal {
                kind: PrincipalKind::Admin,
                scopes: vec![api_key::SCOPE_ADMIN.to_string()],
                custodian_id: None,
            });
        }

        // Otherwise look the key up by hash.
        let key = crate::db::api_keys::find_active_by_hash(state.db(), &presented)
            .await?
            .ok_or(AppError::Unauthorized)?;

        // Best-effort last-used touch, DEBOUNCED. `last_used_at` is a coarse
        // human-facing signal (minute granularity is plenty), so writing it on
        // every authenticated request would add a synchronous UPDATE — and the
        // attendant row churn/WAL — to the hot path of a busy key for no benefit.
        // Only write when the recorded value is missing or older than the debounce
        // window. Never fail the request on it.
        let needs_touch = key
            .last_used_at
            .map(|t| {
                chrono::Utc::now().signed_duration_since(t).num_seconds() >= LAST_USED_DEBOUNCE_SECS
            })
            .unwrap_or(true);
        if needs_touch {
            let _ = crate::db::api_keys::touch_used(state.db(), key.id).await;
        }

        // Meter the request for usage-based billing. Per-custodian keys are the
        // billable principals; counts accumulate in memory and a worker flushes
        // them to the durable rollup. A key bound to a custodian is the common
        // case; a key with no custodian binding is not metered.
        if let Some(custodian_id) = key.custodian_id {
            state.usage().record(custodian_id, key.id);
        }

        Ok(Principal {
            kind: PrincipalKind::ApiKey(key.id),
            scopes: key.scopes,
            custodian_id: key.custodian_id,
        })
    }
}

/// Pull the `Authorization: Bearer <token>` value, if present.
fn bearer_token(parts: &Parts) -> Option<String> {
    let header = parts.headers.get(axum::http::header::AUTHORIZATION)?;
    let value = header.to_str().ok()?;
    let token = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))?;
    let token = token.trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}
