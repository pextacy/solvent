//! Domain records. These map 1:1 to rows and are serialized directly into API
//! responses, so field names are the public API shape.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Custodian {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub network: String,
    pub contract_id: String,
    pub reserve_source_account: Option<String>,
    pub prover_account: Option<String>,
    #[serde(skip_serializing)] // CLI identity name is operational, not public
    pub stellar_source: Option<String>,
    pub paused: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// An API key as stored. The raw token is never persisted; see `auth::api_key`.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ApiKey {
    pub id: Uuid,
    pub custodian_id: Option<Uuid>,
    pub name: String,
    // Loaded by the auth lookup; never read back out or serialized.
    #[allow(dead_code)]
    #[serde(skip_serializing)]
    pub key_hash: String,
    pub key_prefix: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Ledger {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub label: String,
    pub status: String,
    pub root: Option<String>,
    pub account_count: i32,
    pub liability: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub committed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct LedgerEntry {
    pub customer_id: String,
    pub leaf_index: i64,
    pub balance: i64,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ReserveAccount {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub account: String,
    pub label: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ReserveSnapshot {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub sequence: i64,
    pub total_stroops: i64,
    pub per_account: serde_json::Value,
    pub taken_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Attestation {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub onchain_id: i64,
    pub result: bool,
    pub timestamp: i64,
    pub root: String,
    pub prover: String,
    pub reserve_sequence: i64,
    pub ledger_id: Option<Uuid>,
    pub mirrored_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProofRun {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub ledger_id: Uuid,
    pub status: String,
    pub trigger: String,
    pub reserve_total: Option<i64>,
    pub reserve_sequence: Option<i64>,
    pub root: Option<String>,
    pub solvent: Option<bool>,
    pub onchain_attestation_id: Option<i64>,
    pub error: Option<String>,
    pub logs: String,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Schedule {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub ledger_id: Option<Uuid>,
    pub cron: String,
    pub enabled: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub next_run_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
