//! Domain records. These map 1:1 to rows and are serialized directly into API
//! responses, so field names are the public API shape.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

/// Serialize an `i64` as a JSON string. Monetary stroop totals can exceed
/// JavaScript's safe-integer range (2^53 ≈ 9.0e15 stroops ≈ 900M XLM), so they
/// cross the wire as strings to preserve exact precision for JS clients.
fn i64_as_string<S: serde::Serializer>(v: &i64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&v.to_string())
}

/// Same as [`i64_as_string`] for an optional monetary total: serialize `Some` as a
/// string and `None` as JSON null, preserving exact precision for JS clients.
fn opt_i64_as_string<S: serde::Serializer>(v: &Option<i64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(n) => s.serialize_str(&n.to_string()),
        None => s.serialize_none(),
    }
}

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
    /// Subscription tier gating quota-limited features (see [`crate::domain::plan`]).
    #[serde(default)]
    pub plan: String,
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
    // Total liability in stroops; a string on the wire to preserve precision past
    // JS's 2^53 safe-integer limit (see `i64_as_string`).
    #[serde(serialize_with = "opt_i64_as_string")]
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
    /// Ledger sequence the most recent accepted control proof was bound to.
    #[serde(default)]
    pub control_sequence: Option<i64>,
    /// Hex ed25519 signature of the most recent accepted control proof.
    #[serde(default)]
    pub control_signature: Option<String>,
    /// When the control proof was accepted (None = no proof on file).
    #[serde(default)]
    pub control_verified_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ReserveSnapshot {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub sequence: i64,
    #[serde(serialize_with = "i64_as_string")]
    pub total_stroops: i64,
    pub per_account: serde_json::Value,
    /// Per-asset reserve breakdown across all accounts: `[{asset, amount}]`.
    /// `asset` is `"native"` or `"CODE:ISSUER"`; `amount` is in smallest units.
    #[serde(default)]
    pub per_asset: serde_json::Value,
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
    // Reserve total in stroops; a string on the wire to preserve precision past
    // JS's 2^53 safe-integer limit (see `i64_as_string`).
    #[serde(serialize_with = "opt_i64_as_string")]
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

/// A registered webhook endpoint for the premium monitoring tier. The signing
/// `secret` is returned exactly once at creation (see the create handler) and is
/// never serialized on reads, matching how API-key tokens are handled.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct WebhookEndpoint {
    pub id: Uuid,
    pub custodian_id: Uuid,
    pub url: String,
    #[serde(skip_serializing)]
    pub secret: String,
    pub description: Option<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// One attempted delivery of an event to one endpoint. The delivery log is
/// queryable so an operator can debug a receiver that is rejecting deliveries.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct WebhookDelivery {
    pub id: Uuid,
    pub endpoint_id: Uuid,
    pub custodian_id: Uuid,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub status: String,
    pub attempts: i32,
    pub response_status: Option<i32>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub delivered_at: Option<DateTime<Utc>>,
    // Mapped from its column by `FromRow` (the dispatcher schedules it via SQL) but
    // never read in Rust; not part of the public JSON.
    #[allow(dead_code)]
    #[serde(skip_serializing)]
    pub next_attempt_at: DateTime<Utc>,
}

/// The last-observed alert state for a custodian, used to detect transitions.
#[derive(Debug, Clone, FromRow)]
pub struct AlertState {
    #[allow(dead_code)]
    pub custodian_id: Uuid,
    pub status: String,
    pub fingerprint: String,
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
