//! Request and response shapes for the HTTP API, with boundary validation.
//!
//! Validation lives here so every handler rejects malformed input the same way,
//! with a clear `400` message, before any storage or chain work.

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Upper bound on customer rows in a single ledger. Each commit builds a full
/// Poseidon2 Merkle-sum tree synchronously in the request path, so an unbounded
/// entry count is a CPU/DB amplification vector even for an authenticated key.
const MAX_LEDGER_ENTRIES: usize = 50_000;
/// Upper bound on a single `customer_id`. Generous for real ids, tight enough to
/// keep a malicious operator from inflating the tree/DB with huge strings.
const MAX_CUSTOMER_ID_LEN: usize = 128;
/// Stellar networks the backend will talk to. Pinned to the names the CLI and the
/// project's deployment understand, so a free-form value cannot misdirect reads.
const ALLOWED_NETWORKS: [&str; 3] = ["testnet", "futurenet", "mainnet"];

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
        if !ALLOWED_NETWORKS.contains(&self.network.as_str()) {
            return Err(AppError::BadRequest(format!(
                "network must be one of {ALLOWED_NETWORKS:?}"
            )));
        }
        if let Some(a) = &self.reserve_source_account {
            validate_account(a)?;
        }
        if let Some(a) = &self.prover_account {
            validate_account(a)?;
        }
        if let Some(s) = &self.stellar_source {
            validate_stellar_source(s)?;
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

/// A reserve-control proof: an ed25519 signature (hex) by the reserve account's
/// key over the control challenge bound to `sequence`.
#[derive(Debug, Deserialize)]
pub struct SubmitControlProofRequest {
    pub sequence: u32,
    pub signature: String,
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
        if self.entries.len() > MAX_LEDGER_ENTRIES {
            return Err(AppError::BadRequest(format!(
                "ledger has too many entries (max {MAX_LEDGER_ENTRIES})"
            )));
        }
        for e in &self.entries {
            if e.customer_id.trim().is_empty() {
                return Err(AppError::BadRequest("entry customer_id is required".into()));
            }
            if e.customer_id.len() > MAX_CUSTOMER_ID_LEN {
                return Err(AppError::BadRequest(format!(
                    "customer_id exceeds {MAX_CUSTOMER_ID_LEN} characters"
                )));
            }
            // Reject control characters. A newline or carriage return would survive
            // into the prover's per-account CSV and break the host reader, which
            // parses that file line by line: a quoted newline splits one row into
            // two, corrupting the leaf<->balance mapping the guest proves over. The
            // id is only an operator-facing label (the leaf id is the row index), so
            // control chars carry no legitimate meaning here.
            if e.customer_id.chars().any(|c| c.is_control()) {
                return Err(AppError::BadRequest(
                    "customer_id must not contain control characters".into(),
                ));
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
    /// A self-contained, independently-verifiable proof receipt. Present only on a
    /// `checked` result — it carries everything a third party needs to reproduce
    /// the verdict against the contract WITHOUT trusting this server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<InclusionReceipt>,
}

/// A portable inclusion proof. The customer (or anyone) can re-run the on-chain
/// `check_inclusion` from these fields and get the same verdict the contract gave
/// here — the chain is the source of truth, not this API. Every field is a real
/// value: the leaf, the Poseidon2 Merkle path, the attested root, and the exact
/// `stellar` CLI invocation that reproduces the check.
#[derive(Debug, Serialize)]
pub struct InclusionReceipt {
    pub customer_id: String,
    pub leaf_index: i64,
    pub balance: String,
    /// The latest attested commitment root this path resolves to.
    pub root: String,
    /// On-chain attestation the root belongs to (its id, reserve sequence, and
    /// the Unix timestamp the guest committed).
    pub attestation_id: i64,
    pub reserve_sequence: i64,
    pub attestation_timestamp: i64,
    /// The Soroban contract that holds the attestation, and the network it lives
    /// on. These plus the path are sufficient to re-verify independently.
    pub contract_id: String,
    pub network: String,
    /// The Poseidon2 Merkle-sum path, in the exact `InclusionStep` shape the
    /// contract's `check_inclusion` expects: `{ sibling_hash, sibling_sum,
    /// current_is_left }` per step.
    pub path: serde_json::Value,
    /// The exact, runnable `stellar` CLI command that re-checks this receipt on
    /// chain. Supply your own `--source-account`; the read is a simulation, so it
    /// neither signs nor spends. A `true` result confirms inclusion against the
    /// attested root.
    pub onchain_verify_command: String,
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

/// RFC 4648 base32 alphabet used by Stellar strkeys: uppercase A-Z and digits
/// 2-7 only (no 0, 1, 8, 9). Tighter than `is_ascii_alphanumeric`, which would
/// accept malformed ids the chain later rejects.
fn is_strkey_byte(b: u8) -> bool {
    b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b)
}

pub fn validate_account(account: &str) -> AppResult<()> {
    // Stellar strkeys are 56-char base32 (A-Z, 2-7). Keeping the charset tight (in
    // addition to length+prefix) ensures these values are safe to pass to the CLI /
    // on-chain reads.
    if account.len() == 56 && account.starts_with('G') && account.bytes().all(is_strkey_byte) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "invalid Stellar account id: {account}"
        )))
    }
}

pub fn validate_contract_id(id: &str) -> AppResult<()> {
    if id.len() == 56 && id.starts_with('C') && id.bytes().all(is_strkey_byte) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "invalid Soroban contract id: {id}"
        )))
    }
}

/// Validate a `stellar` CLI identity name. It flows unvalidated into the host's
/// `--source-account` argument and the `STELLAR_SOURCE` env var, so restrict it to
/// a safe charset — `^[A-Za-z0-9_-]{1,64}$` — to prevent any argument/env or shell
/// injection through an attacker-chosen identity name.
pub fn validate_stellar_source(source: &str) -> AppResult<()> {
    let ok = (1..=64).contains(&source.len())
        && source
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "stellar_source must be 1-64 chars of letters, digits, '_' or '-'".into(),
        ))
    }
}

// ------------------------------ webhooks ------------------------------------

/// Upper bound on a webhook description, to keep the row tidy.
const MAX_WEBHOOK_DESC_LEN: usize = 256;

/// Register a webhook endpoint for the premium monitoring tier.
#[derive(Debug, Deserialize)]
pub struct CreateWebhookRequest {
    /// Public HTTPS target. Validated and normalized before storage.
    pub url: String,
    /// Optional human label shown in the operator console.
    pub description: Option<String>,
}

impl CreateWebhookRequest {
    /// Validate the request and return the normalized target URL.
    pub fn validate(&self) -> AppResult<String> {
        if let Some(d) = &self.description {
            if d.len() > MAX_WEBHOOK_DESC_LEN {
                return Err(AppError::BadRequest(format!(
                    "description must be at most {MAX_WEBHOOK_DESC_LEN} characters"
                )));
            }
        }
        crate::domain::webhook::validate_url(&self.url)
            .map_err(|e| AppError::BadRequest(e.to_string()))
    }
}

/// Move a custodian to a subscription tier (admin).
#[derive(Debug, Deserialize)]
pub struct SetPlanRequest {
    pub plan: String,
}

impl SetPlanRequest {
    /// Validate the plan name against the known tiers, returning it normalized
    /// (trimmed, lowercased).
    pub fn validate(&self) -> AppResult<String> {
        let plan = self.plan.trim().to_ascii_lowercase();
        if crate::domain::plan::is_valid_plan(&plan) {
            Ok(plan)
        } else {
            Err(AppError::BadRequest(format!(
                "unknown plan '{}'; valid plans are: {}",
                self.plan,
                crate::domain::plan::KNOWN_PLANS.join(", ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(n: usize) -> Vec<LedgerEntryInput> {
        (0..n)
            .map(|i| LedgerEntryInput {
                customer_id: format!("c{i}"),
                balance: 1,
            })
            .collect()
    }

    fn ledger_req(entries: Vec<LedgerEntryInput>) -> CreateLedgerRequest {
        CreateLedgerRequest {
            label: "l".into(),
            entries,
            commit: true,
        }
    }

    #[test]
    fn ledger_at_the_entry_cap_is_accepted_but_over_is_rejected() {
        assert!(ledger_req(entries(MAX_LEDGER_ENTRIES)).validate().is_ok());
        assert!(ledger_req(entries(MAX_LEDGER_ENTRIES + 1))
            .validate()
            .is_err());
    }

    #[test]
    fn over_long_customer_id_is_rejected() {
        let req = ledger_req(vec![LedgerEntryInput {
            customer_id: "x".repeat(MAX_CUSTOMER_ID_LEN + 1),
            balance: 1,
        }]);
        assert!(req.validate().is_err());
        let ok = ledger_req(vec![LedgerEntryInput {
            customer_id: "x".repeat(MAX_CUSTOMER_ID_LEN),
            balance: 1,
        }]);
        assert!(ok.validate().is_ok());
    }

    #[test]
    fn customer_id_with_control_chars_is_rejected() {
        // A newline would break the prover CSV the host reads line by line, so it
        // must be refused at ingestion. Ordinary punctuation (e.g. an email) stays
        // valid — the web inclusion route mirrors exactly this rule.
        for bad in ["alice\nbob", "with\tab", "carriage\rreturn"] {
            let req = ledger_req(vec![LedgerEntryInput {
                customer_id: bad.into(),
                balance: 1,
            }]);
            assert!(req.validate().is_err(), "expected reject for {bad:?}");
        }
        let ok = ledger_req(vec![LedgerEntryInput {
            customer_id: "alice@example.com".into(),
            balance: 1,
        }]);
        assert!(ok.validate().is_ok());
    }

    fn custodian_req(network: &str) -> CreateCustodianRequest {
        CreateCustodianRequest {
            slug: "acme".into(),
            name: "Acme".into(),
            // A well-formed C-strkey: 'C' + 55 base32 chars.
            contract_id: format!("C{}", "A".repeat(55)),
            network: network.into(),
            reserve_source_account: None,
            prover_account: None,
            stellar_source: None,
        }
    }

    #[test]
    fn custodian_network_must_be_allowlisted() {
        for net in ALLOWED_NETWORKS {
            assert!(
                custodian_req(net).validate().is_ok(),
                "{net} should be allowed"
            );
        }
        assert!(custodian_req("evilnet").validate().is_err());
        assert!(custodian_req("").validate().is_err());
    }
}
