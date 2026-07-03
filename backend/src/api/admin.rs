//! Admin API: custodian onboarding and API-key issuance. Requires the global
//! admin principal (the `ADMIN_API_KEY`).

use axum::extract::{Path, State};
use axum::Json;

use crate::api::custodian_or_404;
use crate::api::dto::{
    CreateApiKeyRequest, CreateCustodianRequest, CreatedApiKeyResponse, SetPlanRequest,
};
use crate::auth::api_key::{self, SCOPE_OPERATOR};
use crate::auth::Principal;
use crate::db;
use crate::domain::models::{ApiKey, Custodian};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// `POST /v1/admin/custodians`
pub async fn create_custodian(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<CreateCustodianRequest>,
) -> AppResult<Json<Custodian>> {
    principal.require_admin()?;
    req.validate()?;

    let custodian = db::custodians::create(
        state.db(),
        db::custodians::NewCustodian {
            slug: req.slug,
            name: req.name,
            network: req.network,
            contract_id: req.contract_id,
            reserve_source_account: req.reserve_source_account,
            prover_account: req.prover_account,
            stellar_source: req.stellar_source,
        },
    )
    .await?;
    Ok(Json(custodian))
}

/// `GET /v1/admin/custodians`
pub async fn list_custodians(
    State(state): State<AppState>,
    principal: Principal,
) -> AppResult<Json<Vec<Custodian>>> {
    principal.require_admin()?;
    Ok(Json(db::custodians::list(state.db()).await?))
}

/// `PUT /v1/admin/custodians/:slug/plan`
///
/// Move a custodian to a subscription tier (admin only). The plan gates
/// quota-limited features such as the webhook-endpoint count.
pub async fn set_plan(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<SetPlanRequest>,
) -> AppResult<Json<Custodian>> {
    principal.require_admin()?;
    let custodian = custodian_or_404(&state, &slug).await?;
    let plan = req.validate()?;
    let updated = db::custodians::set_plan(state.db(), custodian.id, &plan).await?;
    Ok(Json(updated))
}

/// `POST /v1/admin/custodians/:slug/api-keys`
pub async fn create_api_key(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<CreateApiKeyRequest>,
) -> AppResult<Json<CreatedApiKeyResponse>> {
    principal.require_admin()?;
    let custodian = custodian_or_404(&state, &slug).await?;

    if req.name.trim().is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    // Default to operator scope; validate any explicit scopes.
    let scopes = if req.scopes.is_empty() {
        vec![SCOPE_OPERATOR.to_string()]
    } else {
        for s in &req.scopes {
            if !api_key::is_valid_scope(s) {
                return Err(AppError::BadRequest(format!("unknown scope: {s}")));
            }
        }
        req.scopes
    };

    let generated = api_key::generate();
    let row = db::api_keys::create(
        state.db(),
        db::api_keys::NewApiKey {
            custodian_id: Some(custodian.id),
            name: req.name,
            key_hash: generated.key_hash,
            key_prefix: generated.key_prefix.clone(),
            scopes: scopes.clone(),
        },
    )
    .await?;

    Ok(Json(CreatedApiKeyResponse {
        id: row.id,
        token: generated.token, // shown exactly once
        key_prefix: generated.key_prefix,
        scopes,
    }))
}

/// `GET /v1/admin/custodians/:slug/api-keys` — lists keys (never the tokens).
pub async fn list_api_keys(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Vec<ApiKey>>> {
    principal.require_admin()?;
    let custodian = custodian_or_404(&state, &slug).await?;
    Ok(Json(
        db::api_keys::list_for_custodian(state.db(), custodian.id).await?,
    ))
}

/// `POST /v1/admin/custodians/:slug/api-keys/:key_id/revoke`
pub async fn revoke_api_key(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, key_id)): Path<(String, uuid::Uuid)>,
) -> AppResult<Json<serde_json::Value>> {
    principal.require_admin()?;
    let _ = custodian_or_404(&state, &slug).await?;
    db::api_keys::revoke(state.db(), key_id).await?;
    Ok(Json(serde_json::json!({ "revoked": key_id })))
}
