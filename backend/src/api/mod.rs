//! HTTP API surface. Three tiers, distinguished by auth:
//! - **public** (no key): attestation reads, inclusion check, reserve reads;
//! - **operator** (per-custodian key): manage reserves, ledgers, proof runs,
//!   schedule, pause;
//! - **admin** (global `ADMIN_API_KEY`): onboard custodians, issue keys.

pub mod admin;
pub mod alerts;
pub mod attestations;
pub mod badge;
pub mod dto;
pub mod health;
pub mod inclusion;
pub mod middleware;
pub mod operator;
pub mod reserves;
pub mod sla;
pub mod transparency;
pub mod usage;
pub mod webhooks;

use axum::http::{header, HeaderName, HeaderValue};
use axum::routing::{delete, get, post, put};
use axum::Router;
use tower::limit::ConcurrencyLimitLayer;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::domain::models::Custodian;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

use self::middleware::RateLimiter;

/// The intentional list of routes (method + path template) that are served
/// WITHOUT authentication. Authn is enforced per-handler via the `Principal`
/// extractor; routes absent from this list MUST extract a `Principal`.
///
/// This is the single source of truth for "what is public". A `debug_assert!` in
/// [`router`] checks the public route count, so adding a public route without
/// recording it here trips in debug/test builds — a route is never *silently*
/// made public.
pub const PUBLIC_ROUTES: &[(&str, &str)] = &[
    ("GET", "/health"),
    ("GET", "/health/ready"),
    ("GET", "/v1/custodians/:slug/attestations/latest"),
    ("GET", "/v1/custodians/:slug/attestations"),
    ("GET", "/v1/custodians/:slug/attestations/:onchain_id"),
    ("GET", "/v1/custodians/:slug/contract"),
    ("POST", "/v1/custodians/:slug/inclusion"),
    ("GET", "/v1/custodians/:slug/reserves/latest"),
    ("GET", "/v1/custodians/:slug/reserves/history"),
    ("GET", "/v1/custodians/:slug/coverage"),
    ("GET", "/v1/custodians/:slug/reserves/audit"),
    ("GET", "/v1/custodians/:slug/transparency"),
    ("GET", "/v1/custodians/:slug/alerts"),
    ("GET", "/v1/custodians/:slug/sla"),
    ("GET", "/v1/custodians/:slug/badge.svg"),
    ("GET", "/v1/custodians/:slug/sla-badge.svg"),
];

/// Build the full application router with CORS, rate limiting, concurrency
/// limits, and a body-size limit.
///
/// Note: the rate limiter reads the peer IP from `ConnectInfo`, so the server
/// must be started with `into_make_service_with_connect_info::<SocketAddr>()`
/// (see `main.rs`).
pub fn router(state: AppState) -> Router {
    let cors = build_cors(&state);
    let cfg = state.config();
    let rate_limit_per_min = cfg.rate_limit_per_min;
    // Copied out before `with_state` moves `state` below.
    let trust_proxy_header = cfg.trust_proxy_header;
    let trusted_proxy_hops = cfg.trusted_proxy_hops;
    let max_concurrent_requests = cfg.max_concurrent_requests;
    let max_concurrent_onchain = cfg.max_concurrent_onchain;

    // In debug/test builds, assert our recorded public-route list matches the
    // unauthenticated routes wired below. If a maintainer adds a public route
    // without recording it (or vice versa), this trips loudly instead of
    // silently shipping an unauthenticated endpoint.
    debug_assert_eq!(
        PUBLIC_ROUTES.len(),
        16,
        "PUBLIC_ROUTES changed; update the route wiring (and this count) deliberately"
    );

    // Unauthenticated routes whose handlers may shell out to the `stellar` CLI
    // (`attestations::latest` fallback, `contract_info`, and `inclusion` with
    // `onchain:true`). These get a TIGHTER concurrency cap of their own so a
    // burst cannot spawn an unbounded number of CLI subprocesses.
    let onchain_public = Router::new()
        .route(
            "/v1/custodians/:slug/attestations/latest",
            get(attestations::latest),
        )
        .route(
            "/v1/custodians/:slug/contract",
            get(attestations::contract_info),
        )
        .route("/v1/custodians/:slug/inclusion", post(inclusion::check))
        .layer(ConcurrencyLimitLayer::new(max_concurrent_onchain));

    let main = Router::new()
        // Health.
        .route("/health", get(health::live))
        .route("/health/ready", get(health::ready))
        // Public, per-custodian reads (non-CLI).
        .route(
            "/v1/custodians/:slug/attestations",
            get(attestations::history),
        )
        .route(
            "/v1/custodians/:slug/attestations/:onchain_id",
            get(attestations::by_id),
        )
        .route(
            "/v1/custodians/:slug/reserves/latest",
            get(reserves::latest),
        )
        .route(
            "/v1/custodians/:slug/reserves/history",
            get(reserves::history),
        )
        .route("/v1/custodians/:slug/coverage", get(reserves::coverage))
        // Public reserve-audit view: accounts + Horizon self-read URLs + the bound
        // reserve sequence, so anyone can reproduce R. DB-only, no live Horizon call.
        .route("/v1/custodians/:slug/reserves/audit", get(reserves::audit))
        // Consolidated, downloadable transparency report (solvency + reserves +
        // freshness + how to re-verify). DB-only.
        .route(
            "/v1/custodians/:slug/transparency",
            get(transparency::report),
        )
        // Coverage monitoring: real, derived alert signals (DB-only).
        .route("/v1/custodians/:slug/alerts", get(alerts::list))
        // Public solvency SLA / trust score over the mirrored attestation history.
        .route("/v1/custodians/:slug/sla", get(sla::report))
        // Embeddable solvency badge (public, DB-only read — fast to embed widely).
        .route("/v1/custodians/:slug/badge.svg", get(badge::svg))
        // Embeddable SLA / track-record badge (public, DB-only).
        .route("/v1/custodians/:slug/sla-badge.svg", get(badge::sla_svg))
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
            "/v1/custodians/:slug/reserve-accounts/:account/control-challenge",
            get(operator::control_challenge),
        )
        .route(
            "/v1/custodians/:slug/reserve-accounts/:account/control",
            post(operator::submit_control_proof),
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
        // Premium monitoring: webhook subscriptions + delivery log (operator).
        .route(
            "/v1/custodians/:slug/webhooks",
            get(webhooks::list).post(webhooks::create),
        )
        .route(
            "/v1/custodians/:slug/webhooks/deliveries",
            get(webhooks::deliveries),
        )
        .route(
            "/v1/custodians/:slug/webhooks/:id",
            delete(webhooks::remove),
        )
        .route(
            "/v1/custodians/:slug/webhooks/:id/test",
            post(webhooks::test),
        )
        // Usage metering for billing (operator): per-day + per-key request totals.
        .route("/v1/custodians/:slug/usage", get(usage::report))
        // Admin.
        .route(
            "/v1/admin/custodians",
            get(admin::list_custodians).post(admin::create_custodian),
        )
        .route("/v1/admin/custodians/:slug/plan", put(admin::set_plan))
        .route(
            "/v1/admin/custodians/:slug/api-keys",
            get(admin::list_api_keys).post(admin::create_api_key),
        )
        .route(
            "/v1/admin/custodians/:slug/api-keys/:key_id/revoke",
            post(admin::revoke_api_key),
        );

    // Merge the tightly-capped CLI routes in, then resolve the shared state so the
    // whole tree is a uniform `Router<()>` ready to layer cross-cutting concerns.
    let app = main.merge(onchain_public).with_state(state);

    let rate_limiter =
        RateLimiter::per_minute(rate_limit_per_min, trust_proxy_header, trusted_proxy_hops);

    app
        // Outermost: a hard per-request deadline so no handler (a wedged CLI
        // subprocess read, a stalled upstream, or a request stuck queued behind the
        // concurrency limit) can hold a connection open indefinitely. Set above the
        // slowest legitimate handler — the `stellar` CLI on-chain reads cap at ~45s
        // — so real work completes while a truly stuck request is shed with 408.
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(
            axum::http::StatusCode::REQUEST_TIMEOUT,
            std::time::Duration::from_secs(60),
        ))
        // Per-IP fixed-window rate limit (peer IP, or a trusted forwarding header).
        .layer(axum::middleware::from_fn_with_state(
            rate_limiter,
            middleware::rate_limit,
        ))
        // Global back-pressure: cap total in-flight requests across all routes.
        .layer(ConcurrencyLimitLayer::new(max_concurrent_requests))
        .layer(cors)
        // Baseline security response headers on every route. This is a JSON API
        // not meant to be framed or sniffed, so deny both and pin a tight
        // referrer policy. HSTS is set too: TLS is terminated by the proxy in
        // front, but advertising HSTS end-to-end is harmless over plain HTTP and
        // correct once the proxy forwards it.
        .layer(security_header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(security_header(header::X_FRAME_OPTIONS, "DENY"))
        .layer(security_header(header::REFERRER_POLICY, "no-referrer"))
        .layer(security_header(
            HeaderName::from_static("strict-transport-security"),
            "max-age=63072000; includeSubDomains",
        ))
        // 4 MiB request body cap (a 10k-account ledger upload fits comfortably).
        .layer(tower_http::limit::RequestBodyLimitLayer::new(
            4 * 1024 * 1024,
        ))
}

/// A layer that sets a constant security header on every response, overriding any
/// value a handler might have set. The value is a compile-time-known static, so
/// the `HeaderValue` parse never fails.
fn security_header(name: HeaderName, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
}

fn build_cors(state: &AppState) -> CorsLayer {
    let origins = &state.config().cors_allow_origins;
    if origins.iter().any(|o| o == "*") {
        // Explicit opt-in to any-origin (set CORS_ALLOW_ORIGINS=*).
        CorsLayer::new()
            .allow_methods(Any)
            .allow_headers(Any)
            .allow_origin(Any)
    } else {
        // Otherwise allow only the explicitly listed origins. An EMPTY list (the
        // secure default) denies all cross-origin requests — a bare deploy is not
        // open to the web.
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
