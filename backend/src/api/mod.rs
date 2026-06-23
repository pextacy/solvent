//! HTTP API surface. Three tiers, distinguished by auth:
//! - **public** (no key): attestation reads, inclusion check, reserve reads;
//! - **operator** (per-custodian key): manage reserves, ledgers, proof runs,
//!   schedule, pause;
//! - **admin** (global `ADMIN_API_KEY`): onboard custodians, issue keys.

pub mod admin;
pub mod attestations;
pub mod dto;
pub mod health;
pub mod inclusion;
pub mod operator;
pub mod reserves;

use axum::routing::{delete, get, post};
use axum::Router;
use axum::http::HeaderValue;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::domain::models::Custodian;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Build the full application router with CORS and a body-size limit.
pub fn router(state: AppState) -> Router {
    let cors = build_cors(&state);

    Router::new()
        // Health.
        .route("/health", get(health::live))
        .route("/health/ready", get(health::ready))
        // Public, per-custodian reads.
        .route(
            "/v1/custodians/:slug/attestations/latest",
            get(attestations::latest),
        )
        .route("/v1/custodians/:slug/attestations", get(attestations::history))
        .route(
            "/v1/custodians/:slug/attestations/:onchain_id",
            get(attestations::by_id),
        )
        .route("/v1/custodians/:slug/contract", get(attestations::contract_info))
        .route("/v1/custodians/:slug/inclusion", post(inclusion::check))
        .route("/v1/custodians/:slug/reserves/latest", get(reserves::latest))
        .route("/v1/custodians/:slug/reserves/history", get(reserves::history))
        .route("/v1/custodians/:slug/coverage", get(reserves::coverage))
        // Operator, per-custodian management.
        .route(
            "/v1/custodians/:slug/reserve-accounts",
            get(operator::list_reserve_accounts).post(operator::add_reserve_account),
        )
        .route(
            "/v1/custodians/:slug/reserve-accounts/:account",
            delete(operator::remove_reserve_account),
        )
        .route(
            "/v1/custodians/:slug/reserves/snapshot",
            post(operator::snapshot_reserves),
        )
        .route(
            "/v1/custodians/:slug/ledgers",
            get(operator::list_ledgers).post(operator::create_ledger),
        )
        .route(
            "/v1/custodians/:slug/ledgers/:ledger_id/commit",
            post(operator::commit_ledger),
        )
        .route(
            "/v1/custodians/:slug/proof-runs",
            get(operator::list_proof_runs).post(operator::trigger_proof_run),
        )
        .route(
            "/v1/custodians/:slug/proof-runs/:run_id",
            get(operator::get_proof_run),
        )
        .route(
            "/v1/custodians/:slug/schedule",
            get(operator::get_schedule).put(operator::set_schedule),
        )
        .route("/v1/custodians/:slug/pause", post(operator::pause))
        .route("/v1/custodians/:slug/unpause", post(operator::unpause))
        // Admin.
        .route(
            "/v1/admin/custodians",
            get(admin::list_custodians).post(admin::create_custodian),
        )
        .route(
            "/v1/admin/custodians/:slug/api-keys",
            get(admin::list_api_keys).post(admin::create_api_key),
        )
        .route(
            "/v1/admin/custodians/:slug/api-keys/:key_id/revoke",
            post(admin::revoke_api_key),
        )
        .layer(cors)
        // 4 MiB request body cap (a 10k-account ledger upload fits comfortably).
        .layer(tower_http::limit::RequestBodyLimitLayer::new(4 * 1024 * 1024))
        .with_state(state)
}

fn build_cors(state: &AppState) -> CorsLayer {
    let origins = &state.config().cors_allow_origins;
    if origins.iter().any(|o| o == "*") {
        CorsLayer::new().allow_methods(Any).allow_headers(Any).allow_origin(Any)
    } else {
        let list: Vec<HeaderValue> = origins
            .iter()
            .filter_map(|o| o.parse::<HeaderValue>().ok())
            .collect();
        CorsLayer::new()
            .allow_methods(Any)
            .allow_headers(Any)
            .allow_origin(AllowOrigin::list(list))
    }
}

/// Load a custodian by slug or return a `404`. Shared by every per-custodian route.
pub async fn custodian_or_404(state: &AppState, slug: &str) -> AppResult<Custodian> {
    crate::db::custodians::find_by_slug(state.db(), slug)
        .await?
        .ok_or_else(|| AppError::NotFound("custodian".into()))
}
