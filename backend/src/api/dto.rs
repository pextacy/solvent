//! Request and response shapes for the HTTP API, with boundary validation.
//!
//! Validation lives here so every handler rejects malformed input the same way,
//! with a clear `400` message, before any storage or chain work.

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

// ----------------------------- admin: custodians ----------------------------

#[derive(Debug, Deserialize)]
pub struct CreateCustodianRequest {
    pub slug: String,
    pub name: String,
    pub contract_id: String,
    #[serde(default = "default_network")]
    pub network: String,
    pub reserve_source_account: Option<String>,
    pub prover_account: Option<String>,
    /// `stellar` CLI identity name used to sign submissions (no secret stored).
    pub stellar_source: Option<String>,
}

fn default_network() -> String {
    "testnet".to_string()
}

impl CreateCustodianRequest {
    pub fn validate(&self) -> AppResult<()> {
        validate_slug(&self.slug)?;
        if self.name.trim().is_empty() {
            return Err(AppError::BadRequest("name is required".into()));
        }
        validate_contract_id(&self.contract_id)?;
        if let Some(a) = &self.reserve_source_account {
            validate_account(a)?;
        }
        if let Some(a) = &self.prover_account {
            validate_account(a)?;
        }
        Ok(())
    }
}

// ----------------------------- admin: api keys -------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateApiKeyRequest {
    pub name: String,
    /// Subset of {read, operator, admin}. Defaults to {operator} if omitted.
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CreatedApiKeyResponse {
    pub id: uuid::Uuid,
    /// The raw token — shown ONLY here, never again.
    pub token: String,
    pub key_prefix: String,
    pub scopes: Vec<String>,
}

// ------------------------------ operator: reserves ---------------------------

#[derive(Debug, Deserialize)]
pub struct AddReserveAccountRequest {
    pub account: String,
    pub label: Option<String>,
}

impl AddReserveAccountRequest {
    pub fn validate(&self) -> AppResult<()> {
        validate_account(&self.account)
    }
}

// ------------------------------ operator: ledgers ----------------------------

#[derive(Debug, Deserialize)]
pub struct CreateLedgerRequest {
    pub label: String,
    pub entries: Vec<LedgerEntryInput>,
    /// Commit (build the Merkle tree) immediately after creating. Default true.
    #[serde(default = "default_true")]
    pub commit: bool,
}

#[derive(Debug, Deserialize)]
pub struct LedgerEntryInput {
    pub customer_id: String,
    pub balance: i64,
}

fn default_true() -> bool {
    true
}

impl CreateLedgerRequest {
    pub fn validate(&self) -> AppResult<()> {
        if self.label.trim().is_empty() {
            return Err(AppError::BadRequest("label is required".into()));
        }
        if self.entries.is_empty() {
            return Err(AppError::BadRequest("entries must not be empty".into()));
        }
        for e in &self.entries {
            if e.customer_id.trim().is_empty() {
                return Err(AppError::BadRequest("entry customer_id is required".into()));
            }
            if e.balance < 0 {
                return Err(AppError::BadRequest(format!(
                    "entry {} has a negative balance; the proven ledger has none",
                    e.customer_id
                )));
            }
        }
        Ok(())
    }
}

// ------------------------------ operator: schedule ---------------------------

#[derive(Debug, Deserialize)]
pub struct SetScheduleRequest {
    /// Standard 6-field cron (sec min hour day-of-month month day-of-week).
    pub cron: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Ledger to prove on each fire; defaults to the latest committed ledger.
    pub ledger_id: Option<uuid::Uuid>,
}

// ------------------------------ public: inclusion ----------------------------

#[derive(Debug, Deserialize)]
pub struct InclusionRequest {
    pub customer_id: String,
    /// The balance the customer claims; a wrong balance yields a real `false`.
    pub balance: String,
    /// When true, additionally verify on-chain via the contract (slower).
    #[serde(default)]
    pub onchain: bool,
}

impl InclusionRequest {
    pub fn validated_balance(&self) -> AppResult<u64> {
        if self.customer_id.trim().is_empty() {
            return Err(AppError::BadRequest("customerId is required".into()));
        }
        self.balance
            .trim()
            .parse::<u64>()
            .map_err(|_| AppError::BadRequest("balance must be a non-negative integer".into()))
    }
}

#[derive(Debug, Serialize)]
pub struct InclusionResponse {
    /// `checked` | `no_attestation` | `not_in_ledger`
    pub status: String,
    pub included: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaf_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_balance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ledger_balance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Present when the on-chain re-verification ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onchain_included: Option<bool>,
}

// --------------------------------- validators --------------------------------

pub fn validate_slug(slug: &str) -> AppResult<()> {
    let ok = !slug.is_empty()
        && slug.len() <= 64
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "slug must be lowercase letters, digits, and dashes (max 64)".into(),
        ))
    }
}

pub fn validate_account(account: &str) -> AppResult<()> {
    if account.len() == 56 && account.starts_with('G') {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "invalid Stellar account id: {account}"
        )))
    }
}

pub fn validate_contract_id(id: &str) -> AppResult<()> {
    if id.len() == 56 && id.starts_with('C') {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "invalid Soroban contract id: {id}"
        )))
    }
}
