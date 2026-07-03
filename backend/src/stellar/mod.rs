//! Stellar integration: live reserve reads (Horizon) and authoritative contract
//! reads (Soroban, via the `stellar` CLI). The contract stays the source of truth
//! for attestations and inclusion results.

pub mod control;
pub mod horizon;
pub mod soroban;

use std::time::Duration;

use anyhow::Result;
use reqwest::Client;

pub use horizon::ReserveRead;
pub use soroban::{OnchainAttestation, OnchainContractInfo};

use crate::config::StellarConfig;

/// A cheap-to-clone Stellar access handle: a shared HTTP client plus the network
/// config. Held in `AppState` and used by handlers and workers alike.
#[derive(Clone)]
pub struct StellarClient {
    http: Client,
    cfg: StellarConfig,
}

impl StellarClient {
    pub fn new(cfg: StellarConfig) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("solvent-backend")
            .build()?;
        Ok(Self { http, cfg })
    }

    /// Live reserve read over `accounts` at the latest ledger sequence.
    pub async fn read_reserves(&self, accounts: &[String]) -> Result<ReserveRead> {
        horizon::read_reserves(&self.http, &self.cfg.horizon_url, accounts).await
    }

    /// The latest closed ledger sequence — used to bind a fresh reserve-control
    /// challenge.
    pub async fn latest_ledger_sequence(&self) -> Result<u32> {
        horizon::latest_ledger_sequence(&self.http, &self.cfg.horizon_url).await
    }

    /// On-chain attestation count for a contract.
    pub async fn attestation_count(&self, source: &str, contract_id: &str) -> Result<i64> {
        soroban::attestation_count(&self.cfg, source, contract_id).await
    }

    /// Latest on-chain attestation, or `None`.
    pub async fn latest_attestation(
        &self,
        source: &str,
        contract_id: &str,
    ) -> Result<Option<OnchainAttestation>> {
        soroban::latest_attestation(&self.cfg, source, contract_id).await
    }

    /// A specific on-chain attestation by id, or `None`.
    pub async fn attestation_by_id(
        &self,
        source: &str,
        contract_id: &str,
        id: i64,
    ) -> Result<Option<OnchainAttestation>> {
        soroban::attestation_by_id(&self.cfg, source, contract_id, id).await
    }

    /// The contract's pinned config + counters (`config`/`version`/`count`).
    pub async fn contract_info(
        &self,
        source: &str,
        contract_id: &str,
    ) -> Result<OnchainContractInfo> {
        soroban::contract_info(&self.cfg, source, contract_id).await
    }

    /// Authoritative on-chain `check_inclusion`.
    pub async fn check_inclusion(
        &self,
        source: &str,
        contract_id: &str,
        id: u64,
        balance: u64,
        path_json: &str,
    ) -> Result<bool> {
        soroban::check_inclusion(&self.cfg, source, contract_id, id, balance, path_json).await
    }
}
