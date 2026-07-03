//! API usage reporting (billing foundation).
//!
//! Operator-scoped read over the durable `api_usage` rollup: total requests, a
//! daily series, and a per-key breakdown over a window. This is the metered usage
//! a custodian is billed from — derived from real counted requests, not estimated.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::auth::api_key::SCOPE_OPERATOR;
use crate::auth::Principal;
use crate::db;
use crate::error::AppResult;
use crate::state::AppState;

/// Default reporting window, in days.
const DEFAULT_DAYS: i64 = 30;
/// Cap so a single query never scans an unbounded window.
const MAX_DAYS: i64 = 366;

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    pub days: Option<i64>,
}

/// `GET /v1/custodians/:slug/usage?days=30`
pub async fn report(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Query(q): Query<UsageQuery>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let days = q.days.unwrap_or(DEFAULT_DAYS).clamp(1, MAX_DAYS);

    let total = db::usage::total_requests(state.db(), custodian.id, days).await?;
    let daily = db::usage::daily_totals(state.db(), custodian.id, days).await?;
    let by_key = db::usage::totals_by_key(state.db(), custodian.id, days).await?;

    Ok(Json(json!({
        "custodian": custodian.slug,
        "windowDays": days,
        "totalRequests": total,
        "daily": daily,
        "byKey": by_key,
    })))
}
