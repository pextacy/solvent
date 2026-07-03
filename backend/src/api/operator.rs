//! Operator API: per-custodian management. Every handler requires an operator (or
//! admin) principal bound to the custodian named in the path.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::custodian_or_404;
use crate::api::dto::{
    AddReserveAccountRequest, CreateLedgerRequest, SetScheduleRequest, SubmitControlProofRequest,
};
use crate::auth::api_key::SCOPE_OPERATOR;
use crate::auth::Principal;
use crate::cron_util::next_fire;
use crate::db;
use crate::domain::models::{Ledger, ProofRun, ReserveAccount, ReserveSnapshot, Schedule};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
}

// -------------------------------- reserve accounts ---------------------------

/// `POST /v1/custodians/:slug/reserve-accounts`
pub async fn add_reserve_account(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<AddReserveAccountRequest>,
) -> AppResult<Json<ReserveAccount>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    req.validate()?;
    let row =
        db::reserves::add_account(state.db(), custodian.id, &req.account, req.label.as_deref())
            .await?;
    Ok(Json(row))
}

/// `GET /v1/custodians/:slug/reserve-accounts`
pub async fn list_reserve_accounts(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Vec<ReserveAccount>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    Ok(Json(
        db::reserves::list_accounts(state.db(), custodian.id).await?,
    ))
}

/// `DELETE /v1/custodians/:slug/reserve-accounts/:account`
pub async fn remove_reserve_account(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, account)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let removed = db::reserves::remove_account(state.db(), custodian.id, &account).await?;
    if removed == 0 {
        return Err(AppError::NotFound("reserve account".into()));
    }
    Ok(Json(json!({ "removed": account })))
}

/// `GET /v1/custodians/:slug/reserve-accounts/:account/control-challenge`
///
/// Returns the exact message the operator must sign with the reserve account's
/// key to prove control, bound to the current latest ledger sequence so the proof
/// is fresh. The operator signs this string and POSTs the signature back.
pub async fn control_challenge(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, account)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let sequence = state
        .stellar()
        .latest_ledger_sequence()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    let challenge = crate::stellar::control::control_challenge(&custodian.slug, &account, sequence);
    Ok(Json(json!({
        "account": account,
        "sequence": sequence,
        "challenge": challenge,
        "instructions": "Sign this exact UTF-8 string with the reserve account's \
                         secret key (ed25519) and POST { sequence, signature } (hex) to \
                         the control endpoint.",
    })))
}

/// `POST /v1/custodians/:slug/reserve-accounts/:account/control`
///
/// Accept a reserve-control proof: an ed25519 signature, by the account's key,
/// over the control challenge for the given sequence. Verifies the signature and
/// records it. This proves the custodian controls the account's signing key — not
/// merely that the address holds a balance.
pub async fn submit_control_proof(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, account)): Path<(String, String)>,
    Json(req): Json<SubmitControlProofRequest>,
) -> AppResult<Json<ReserveAccount>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;

    let ok = crate::stellar::control::verify_reserve_control(
        &custodian.slug,
        &account,
        req.sequence,
        &req.signature,
    )
    .map_err(|e| AppError::BadRequest(e.to_string()))?;
    if !ok {
        return Err(AppError::BadRequest(
            "reserve-control signature did not verify against the account key".into(),
        ));
    }
    let row = db::reserves::set_control_proof(
        state.db(),
        custodian.id,
        &account,
        req.sequence as i64,
        &req.signature,
    )
    .await?
    .ok_or_else(|| AppError::NotFound("reserve account".into()))?;
    Ok(Json(row))
}

/// `POST /v1/custodians/:slug/reserves/snapshot` — force a live reserve read now.
pub async fn snapshot_reserves(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<ReserveSnapshot>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;

    let accounts = db::reserves::account_ids(state.db(), custodian.id).await?;
    if accounts.is_empty() {
        return Err(AppError::Conflict("no reserve accounts configured".into()));
    }
    let read = state
        .stellar()
        .read_reserves(&accounts)
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;

    let per_account = json!(read
        .per_account
        .iter()
        .map(|(a, s)| json!({ "account": a, "stroops": s }))
        .collect::<Vec<_>>());
    let per_asset = json!(read
        .per_asset
        .iter()
        .map(|(asset, amount)| json!({ "asset": asset, "amount": amount.to_string() }))
        .collect::<Vec<_>>());

    let snap = db::reserves::insert_snapshot(
        state.db(),
        custodian.id,
        db::reserves::NewSnapshot {
            sequence: read.sequence as i64,
            total_stroops: i64::try_from(read.total_stroops)
                .map_err(|_| AppError::Upstream("reserve total exceeds i64".into()))?,
            per_account,
            per_asset,
        },
    )
    .await?;
    Ok(Json(snap))
}

// ------------------------------------ ledgers --------------------------------

/// `POST /v1/custodians/:slug/ledgers` — create a ledger and (by default) commit
/// it, building the Poseidon2 Merkle-sum tree.
pub async fn create_ledger(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<CreateLedgerRequest>,
) -> AppResult<Json<Ledger>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    req.validate()?;

    let entries: Vec<db::ledgers::InputEntry> = req
        .entries
        .into_iter()
        .map(|e| db::ledgers::InputEntry {
            customer_id: e.customer_id,
            balance: e.balance,
        })
        .collect();

    let ledger =
        db::ledgers::create_with_entries(state.db(), custodian.id, &req.label, &entries).await?;
    let ledger = if req.commit {
        db::ledgers::commit(state.db(), ledger.id).await?
    } else {
        ledger
    };
    Ok(Json(ledger))
}

/// `GET /v1/custodians/:slug/ledgers`
pub async fn list_ledgers(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Vec<Ledger>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    Ok(Json(
        db::ledgers::list_for_custodian(state.db(), custodian.id).await?,
    ))
}

/// `POST /v1/custodians/:slug/ledgers/:ledger_id/commit`
pub async fn commit_ledger(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, ledger_id)): Path<(String, uuid::Uuid)>,
) -> AppResult<Json<Ledger>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let ledger = db::ledgers::find(state.db(), ledger_id)
        .await?
        .filter(|l| l.custodian_id == custodian.id)
        .ok_or_else(|| AppError::NotFound("ledger".into()))?;
    Ok(Json(db::ledgers::commit(state.db(), ledger.id).await?))
}

// ---------------------------------- proof runs -------------------------------

#[derive(Debug, Deserialize)]
pub struct TriggerProofRequest {
    /// Ledger to prove; defaults to the latest committed ledger.
    pub ledger_id: Option<uuid::Uuid>,
}

/// `POST /v1/custodians/:slug/proof-runs` — enqueue a proving run. The prover
/// worker picks it up, runs the real RISC Zero proof, and submits on-chain.
pub async fn trigger_proof_run(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<TriggerProofRequest>,
) -> AppResult<Json<ProofRun>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;

    let ledger = match req.ledger_id {
        Some(id) => db::ledgers::find(state.db(), id)
            .await?
            .filter(|l| l.custodian_id == custodian.id && l.status == "committed")
            .ok_or_else(|| AppError::BadRequest("ledger not found or not committed".into()))?,
        None => db::ledgers::latest_committed(state.db(), custodian.id)
            .await?
            .ok_or_else(|| AppError::Conflict("no committed ledger to prove".into()))?,
    };

    let run = db::proof_runs::enqueue(state.db(), custodian.id, ledger.id, "manual").await?;
    Ok(Json(run))
}

/// `GET /v1/custodians/:slug/proof-runs`
pub async fn list_proof_runs(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<ProofRun>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    Ok(Json(
        db::proof_runs::list_for_custodian(state.db(), custodian.id, limit).await?,
    ))
}

/// `GET /v1/custodians/:slug/proof-runs/:run_id`
pub async fn get_proof_run(
    State(state): State<AppState>,
    principal: Principal,
    Path((slug, run_id)): Path<(String, uuid::Uuid)>,
) -> AppResult<Json<ProofRun>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    db::proof_runs::find(state.db(), run_id)
        .await?
        .filter(|r| r.custodian_id == custodian.id)
        .map(Json)
        .ok_or_else(|| AppError::NotFound("proof run".into()))
}

// ----------------------------------- schedule --------------------------------

/// `PUT /v1/custodians/:slug/schedule`
pub async fn set_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
    Json(req): Json<SetScheduleRequest>,
) -> AppResult<Json<Schedule>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;

    // Validate the cron and compute the first fire time.
    let next = if req.enabled {
        Some(next_fire(&req.cron, Utc::now())?)
    } else {
        // Still validate even when disabled, so a bad expression is rejected now.
        next_fire(&req.cron, Utc::now())?;
        None
    };

    // If a ledger was named, ensure it belongs to this custodian.
    if let Some(lid) = req.ledger_id {
        let ok = db::ledgers::find(state.db(), lid)
            .await?
            .map(|l| l.custodian_id == custodian.id)
            .unwrap_or(false);
        if !ok {
            return Err(AppError::BadRequest(
                "ledger_id does not belong to this custodian".into(),
            ));
        }
    }

    let schedule = db::schedules::upsert(
        state.db(),
        custodian.id,
        req.ledger_id,
        &req.cron,
        req.enabled,
        next,
    )
    .await?;
    Ok(Json(schedule))
}

/// `GET /v1/custodians/:slug/schedule`
pub async fn get_schedule(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Option<Schedule>>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    Ok(Json(
        db::schedules::find_for_custodian(state.db(), custodian.id).await?,
    ))
}

// ------------------------------------- pause ---------------------------------

/// `POST /v1/custodians/:slug/pause`
pub async fn pause(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    set_paused(state, principal, slug, true).await
}

/// `POST /v1/custodians/:slug/unpause`
pub async fn unpause(
    State(state): State<AppState>,
    principal: Principal,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    set_paused(state, principal, slug, false).await
}

async fn set_paused(
    state: AppState,
    principal: Principal,
    slug: String,
    paused: bool,
) -> AppResult<Json<Value>> {
    let custodian = custodian_or_404(&state, &slug).await?;
    principal.require_custodian_scope(custodian.id, SCOPE_OPERATOR)?;
    db::custodians::set_paused(state.db(), custodian.id, paused).await?;
    Ok(Json(json!({ "slug": slug, "paused": paused })))
}
