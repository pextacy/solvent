#![no_std]
//! Solvent verifier contract (Soroban).
//!
//! The contract is the on-chain root of trust for a solvency attestation. It
//! pins the RISC Zero verifier and the Solvent guest's image id at construction,
//! verifies every submitted receipt against *those pinned values*, and persists
//! the attestation the receipt carries. Because the verifier address and the
//! image id are stored — not taken from the caller — a submitter cannot swap in
//! a permissive verifier or a foreign program to forge an attestation. The proof
//! stays on the critical path.
//!
//! ## Lifecycle
//! - `__constructor(admin, verifier, image_id)` — pin the administrator, the
//!   RISC Zero Stellar verifier contract, and the guest image id.
//!
//! ## Attestations (Phases 1, 3, 4)
//! - `submit(seal, public_outputs, prover) -> u32` — verify the receipt against
//!   the pinned verifier + image id, bind the public outputs to it, store the
//!   attestation, emit a `submit` event, return its id.
//! - `latest() -> Option<Attestation>` — the most recent attestation.
//! - `attestation(id) -> Option<Attestation>` — an attestation by id.
//! - `count() -> u32` — number of attestations written.
//!
//! ## Inclusion (Phase 5)
//! - `check_inclusion(id, balance, path) -> bool` — recompute the Poseidon2
//!   Merkle path against the **latest** attestation's root.
//! - `check_inclusion_at(att_id, id, balance, path) -> bool` — same, against a
//!   chosen historical attestation's root.
//!
//! ## Administration
//! - `set_verifier`, `set_image_id`, `set_admin`, `pause`, `unpause`, `upgrade`
//!   — all gated on the admin's auth. Rotation exists because the testnet
//!   verifier can be wiped by a reset and the image id changes whenever the
//!   guest changes.
//!
//! ## Views
//! - `admin`, `verifier`, `image_id`, `paused`, `config`, `version`.
//!
//! HARD RULE: the contract's Poseidon2 is `solvent_crypto`'s — byte-for-byte the
//! guest's — so `check_inclusion` recomputes the guest's exact tree. The shared
//! `solvent_crypto::test_vector()` is the build-blocking guard for that.

use solvent_crypto::InclusionVerifier;
use soroban_sdk::{
    contract, contractclient, contracterror, contractevent, contractimpl, contracttype,
    panic_with_error, Address, Bytes, BytesN, Env, Vec,
};

/// Cross-contract client for the RISC Zero Stellar verifier (Nethermind router /
/// Groth16 verifier). `verify` returns unit on success and traps on a failed
/// proof, so a returning call proves the receipt verified on-chain. This is the
/// receipt-to-contract integration that `submit` builds on.
#[contractclient(name = "VerifierClient")]
pub trait RiscZeroVerifier {
    fn verify(env: Env, seal: Bytes, image_id: BytesN<32>, journal: BytesN<32>);
}

/// The attestation record stored on success. These are exactly the fields the
/// view is allowed to display — no invented fields.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct Attestation {
    /// Solvency outcome (`R >= L`), read from the verified public outputs.
    pub result: bool,
    /// Attestation timestamp — a verified public output committed by the guest.
    pub timestamp: u64,
    /// Liability commitment root (Poseidon2 Merkle-sum tree root).
    pub root: BytesN<32>,
    /// Account that submitted the proof.
    pub prover: Address,
    /// Stellar ledger sequence at which reserve balances were read.
    pub reserve_sequence: u32,
}

/// One step of a customer's inclusion path: the sibling node at this level and
/// whether the running (accumulated) node is the LEFT child here. Assembled
/// off-chain from the stored Merkle nodes; recomputed on-chain by
/// `check_inclusion`. Mirrors `solvent_crypto::PathStep`.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct InclusionStep {
    /// Sibling node hash (32-byte big-endian field element).
    pub sibling_hash: BytesN<32>,
    /// Sum of the sibling's subtree.
    pub sibling_sum: u64,
    /// True when the running node is the left child (sibling on the right).
    pub current_is_left: bool,
}

/// Read-only snapshot of the contract configuration, for operators and the UI.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The administrator authorized to rotate config and upgrade.
    pub admin: Address,
    /// The pinned RISC Zero Stellar verifier contract.
    pub verifier: Address,
    /// The pinned Solvent guest image id every receipt must prove under.
    pub image_id: BytesN<32>,
    /// Whether `submit` is currently paused.
    pub paused: bool,
}

/// Emitted by `submit` for each stored attestation, so the off-chain indexer can
/// subscribe to `("submit", id)` rather than poll. Carries the full record.
#[contractevent(topics = ["submit"], data_format = "vec")]
#[derive(Clone, Debug, PartialEq)]
pub struct SubmitEvent {
    #[topic]
    pub id: u32,
    pub result: bool,
    pub root: BytesN<32>,
    pub prover: Address,
    pub reserve_sequence: u32,
    pub timestamp: u64,
}

/// Emitted when the pinned verifier is rotated. Topics: `("config", "verifier")`.
#[contractevent(topics = ["config", "verifier"], data_format = "single-value")]
#[derive(Clone, Debug, PartialEq)]
pub struct VerifierRotated {
    pub verifier: Address,
}

/// Emitted when the pinned image id is rotated. Topics: `("config", "image_id")`.
#[contractevent(topics = ["config", "image_id"], data_format = "single-value")]
#[derive(Clone, Debug, PartialEq)]
pub struct ImageIdRotated {
    pub image_id: BytesN<32>,
}

/// Emitted when administration is transferred. Topics: `("config", "admin")`.
#[contractevent(topics = ["config", "admin"], data_format = "single-value")]
#[derive(Clone, Debug, PartialEq)]
pub struct AdminTransferred {
    pub admin: Address,
}

/// Emitted when the pause flag changes. Topics: `("config", "paused")`.
#[contractevent(topics = ["config", "paused"], data_format = "single-value")]
#[derive(Clone, Debug, PartialEq)]
pub struct PauseSet {
    pub paused: bool,
}

#[contracttype]
pub enum DataKey {
    /// The administrator address.
    Admin,
    /// The pinned RISC Zero verifier contract address.
    Verifier,
    /// The pinned guest image id.
    ImageId,
    /// Emergency pause flag for `submit`.
    Paused,
    /// The latest stored attestation.
    Latest,
    /// Number of attestations written (next id).
    Count,
    /// An attestation by id.
    Att(u32),
    /// Marker that a given public-output journal digest has already been
    /// submitted, keyed by that 32-byte digest. Used to reject replays.
    Seen(BytesN<32>),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    /// `public_outputs` was not the canonical 45-byte journal encoding.
    BadPublicOutputs = 1,
    /// The contract was constructed but its config is somehow missing — should
    /// never happen post-construction; defends reads against a corrupt instance.
    NotInitialized = 2,
    /// `submit` was called while the contract is paused.
    Paused = 3,
    /// The attestation counter would overflow `u32` — unreachable in practice,
    /// but handled explicitly rather than relying on the build's overflow checks.
    CounterOverflow = 4,
    /// This exact proof (same public-output journal) was already submitted.
    /// Rejected so a public, already-verified seal cannot be **replayed** to mint
    /// a duplicate attestation or reset `latest()` to stale data.
    DuplicateAttestation = 5,
}

/// Canonical journal length: `root(32) || solvent(1) || timestamp(8 BE) ||
/// reserve_sequence(4 BE)`. Must match `solvent_crypto::PublicOutputs::LEN`.
const JOURNAL_LEN: u32 = 45;

// Keep the instance (and the persisted attestations) alive well past a demo run.
const TTL_THRESHOLD: u32 = 17_280; // ~1 day of ledgers
const TTL_EXTEND: u32 = 535_679; // ~31 days, the max bump

#[contract]
pub struct SolventContract;

#[contractimpl]
impl SolventContract {
    /// Pin the administrator, the RISC Zero Stellar verifier, and the Solvent
    /// guest image id at deploy time. Runs exactly once (Soroban invokes the
    /// constructor on deploy). After this, the verifier and image id are fixed
    /// inputs to every `submit`, not caller-supplied — that is what keeps a
    /// forged or permissive verifier off the path.
    pub fn __constructor(env: Env, admin: Address, verifier: Address, image_id: BytesN<32>) {
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Verifier, &verifier);
        storage.set(&DataKey::ImageId, &image_id);
        storage.set(&DataKey::Paused, &false);
        storage.set(&DataKey::Count, &0u32);
        storage.extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
    }

    /// Contract interface version.
    pub fn version(_env: Env) -> u32 {
        1
    }

    // ------------------------------ attestations ---------------------------

    /// Verify a RISC Zero receipt against the **pinned** verifier + image id and
    /// persist the attestation it carries.
    ///
    /// 1. The contract must not be paused.
    /// 2. `prover` authorizes the submission.
    /// 3. The public outputs are **bound to the receipt**: the contract computes
    ///    `journal_digest = sha256(public_outputs)` and hands it, with the pinned
    ///    `image_id`, to the pinned verifier. The verifier traps unless the seal
    ///    proves *that* journal under *that* image id, so neither tampered
    ///    outputs nor a foreign program can be stored.
    /// 4. The verified outputs are parsed into an `Attestation`, stored as the
    ///    latest and by id, a `submit` event is emitted, and the id is returned.
    ///
    /// Rejects invalid receipts (the verifier cross-call traps) and malformed
    /// public outputs (`Error::BadPublicOutputs`).
    pub fn submit(env: Env, seal: Bytes, public_outputs: Bytes, prover: Address) -> u32 {
        Self::require_not_paused(&env);
        prover.require_auth();

        if public_outputs.len() != JOURNAL_LEN {
            panic_with_error!(&env, Error::BadPublicOutputs);
        }

        // Bind the public outputs to the receipt and verify on-chain against the
        // pinned verifier + image id. The verifier returns unit on success and
        // traps on an invalid proof.
        let verifier = Self::verifier(env.clone());
        let image_id = Self::image_id(env.clone());
        let journal_digest = env.crypto().sha256(&public_outputs).to_bytes();

        // Replay guard: a verified seal + its public outputs are public, so without
        // this anyone could re-submit a months-old valid proof to mint a duplicate
        // attestation and reset `latest()` to stale data. The journal digest
        // uniquely identifies the proven statement; reject one we have already
        // stored. Checked before the (gas-costly) verifier cross-call.
        let seen_key = DataKey::Seen(journal_digest.clone());
        if env.storage().persistent().has(&seen_key) {
            panic_with_error!(&env, Error::DuplicateAttestation);
        }

        VerifierClient::new(&env, &verifier).verify(&seal, &image_id, &journal_digest);

        let attestation = parse_outputs(&env, &public_outputs, prover);

        let id: u32 = env
            .storage()
            .instance()
            .get(&DataKey::Count)
            .unwrap_or(0u32);
        let next = match id.checked_add(1) {
            Some(n) => n,
            None => panic_with_error!(&env, Error::CounterOverflow),
        };
        env.storage().instance().set(&DataKey::Count, &next);
        env.storage().instance().set(&DataKey::Latest, &attestation);
        env.storage()
            .persistent()
            .set(&DataKey::Att(id), &attestation);
        env.storage()
            .persistent()
            .extend_ttl(&DataKey::Att(id), TTL_THRESHOLD, TTL_EXTEND);
        // Record this journal digest so the exact proof cannot be replayed.
        env.storage().persistent().set(&seen_key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&seen_key, TTL_THRESHOLD, TTL_EXTEND);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);

        // Publish the attestation so the indexer can subscribe rather than poll.
        SubmitEvent {
            id,
            result: attestation.result,
            root: attestation.root.clone(),
            prover: attestation.prover.clone(),
            reserve_sequence: attestation.reserve_sequence,
            timestamp: attestation.timestamp,
        }
        .publish(&env);

        id
    }

    /// Returns the latest stored attestation, if any. Empty until the first
    /// `submit` succeeds. The empty case is a real state, surfaced as `None`.
    pub fn latest(env: Env) -> Option<Attestation> {
        env.storage().instance().get(&DataKey::Latest)
    }

    /// Returns the attestation with the given id, if it exists.
    ///
    /// Reading an existing historical attestation also bumps its TTL, so records
    /// that are actively read do not silently archive after the ~31-day persistent
    /// TTL — historical inclusion proofs keep working as long as they are used.
    pub fn attestation(env: Env, id: u32) -> Option<Attestation> {
        let key = DataKey::Att(id);
        let att: Option<Attestation> = env.storage().persistent().get(&key);
        if att.is_some() {
            env.storage()
                .persistent()
                .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        }
        att
    }

    /// Number of attestations written (the id the next `submit` will return).
    pub fn count(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::Count)
            .unwrap_or(0u32)
    }

    // -------------------------------- inclusion ----------------------------

    /// Phase 5: confirm a customer leaf is in the **latest** proven set.
    ///
    /// Recomputes the Poseidon2 Merkle-sum path from the leaf `(id, balance)` up
    /// through `path` and returns whether it resolves to the root of the latest
    /// attestation. The Poseidon2 here is `solvent_crypto`'s — byte-for-byte the
    /// guest's hash that built the committed tree — so a true result means this
    /// exact `(id, balance)` was committed under the attested root.
    ///
    /// Returns `false` (a real negative result, never a trap) when there is no
    /// attestation yet, the leaf/path does not resolve to the stored root
    /// (excluded leaf or wrong balance), or a subtree sum overflows.
    pub fn check_inclusion(env: Env, id: u64, balance: u64, path: Vec<InclusionStep>) -> bool {
        match Self::latest(env.clone()) {
            Some(att) => inclusion_resolves(&att.root, id, balance, &path),
            None => false,
        }
    }

    /// Phase 5: confirm a customer leaf is in the set proven by a **specific**
    /// historical attestation (`att_id`). Same semantics as `check_inclusion`,
    /// against `attestation(att_id)`'s root; `false` when that attestation does
    /// not exist.
    pub fn check_inclusion_at(
        env: Env,
        att_id: u32,
        id: u64,
        balance: u64,
        path: Vec<InclusionStep>,
    ) -> bool {
        match Self::attestation(env.clone(), att_id) {
            Some(att) => inclusion_resolves(&att.root, id, balance, &path),
            None => false,
        }
    }

    // ------------------------------- views ---------------------------------

    /// The administrator authorized to rotate config and upgrade.
    pub fn admin(env: Env) -> Address {
        get_or_panic(&env, &DataKey::Admin)
    }

    /// The pinned RISC Zero Stellar verifier contract address.
    pub fn verifier(env: Env) -> Address {
        get_or_panic(&env, &DataKey::Verifier)
    }

    /// The pinned Solvent guest image id every receipt must prove under.
    pub fn image_id(env: Env) -> BytesN<32> {
        get_or_panic(&env, &DataKey::ImageId)
    }

    /// Whether `submit` is currently paused.
    pub fn paused(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    /// A read-only snapshot of the full configuration, for operators and the UI.
    pub fn config(env: Env) -> Config {
        Config {
            admin: Self::admin(env.clone()),
            verifier: Self::verifier(env.clone()),
            image_id: Self::image_id(env.clone()),
            paused: Self::paused(env),
        }
    }

    // ---------------------------- administration ---------------------------

    /// Rotate the pinned verifier contract (admin only). Needed because the
    /// testnet verifier can be wiped by a reset and redeployed at a new address.
    pub fn set_verifier(env: Env, verifier: Address) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::Verifier, &verifier);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        VerifierRotated { verifier }.publish(&env);
    }

    /// Rotate the pinned guest image id (admin only). Needed whenever the guest
    /// program changes — only proofs from the registered guest are accepted.
    pub fn set_image_id(env: Env, image_id: BytesN<32>) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::ImageId, &image_id);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        ImageIdRotated { image_id }.publish(&env);
    }

    /// Transfer administration to a new account (admin only). `new_admin` must
    /// also authorize, so a typo cannot strand the contract with an unusable
    /// admin.
    pub fn set_admin(env: Env, new_admin: Address) {
        Self::require_admin(&env);
        new_admin.require_auth();
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        AdminTransferred { admin: new_admin }.publish(&env);
    }

    /// Halt `submit` (admin only). Reads and inclusion checks stay available.
    pub fn pause(env: Env) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::Paused, &true);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        PauseSet { paused: true }.publish(&env);
    }

    /// Resume `submit` (admin only).
    pub fn unpause(env: Env) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::Paused, &false);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
        PauseSet { paused: false }.publish(&env);
    }

    /// Upgrade the contract Wasm to `new_wasm_hash` (admin only). The stored
    /// config and attestations persist across the upgrade.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) {
        Self::require_admin(&env);
        env.deployer().update_current_contract_wasm(new_wasm_hash);
    }

    // ------------------------------- helpers -------------------------------

    fn require_admin(env: &Env) {
        Self::admin(env.clone()).require_auth();
    }

    fn require_not_paused(env: &Env) {
        if Self::paused(env.clone()) {
            panic_with_error!(env, Error::Paused);
        }
    }
}

/// Fold the leaf `(id, balance)` and `path` through the shared Poseidon2 verifier
/// and report whether it resolves to `root`. Never traps.
fn inclusion_resolves(root: &BytesN<32>, id: u64, balance: u64, path: &Vec<InclusionStep>) -> bool {
    let mut acc = InclusionVerifier::new(id, balance);
    for step in path.iter() {
        acc.step(
            &step.sibling_hash.to_array(),
            step.sibling_sum,
            step.current_is_left,
        );
    }
    acc.matches(&root.to_array())
}

/// Read an instance config value that construction must have set; trap with
/// `NotInitialized` if it is somehow absent (a corrupt instance), rather than
/// panicking on an unwrap.
fn get_or_panic<T: soroban_sdk::TryFromVal<Env, soroban_sdk::Val>>(env: &Env, key: &DataKey) -> T {
    match env.storage().instance().get(key) {
        Some(v) => v,
        None => panic_with_error!(env, Error::NotInitialized),
    }
}

/// Parse the canonical 45-byte journal into an `Attestation`. Layout:
/// `root(32) || solvent(1) || timestamp(8 BE) || reserve_sequence(4 BE)`.
/// The length is checked by the caller.
fn parse_outputs(env: &Env, po: &Bytes, prover: Address) -> Attestation {
    let mut root = [0u8; 32];
    for (i, slot) in root.iter_mut().enumerate() {
        *slot = po.get(i as u32).unwrap();
    }

    let solvent = po.get(32).unwrap() != 0;

    let mut ts = [0u8; 8];
    for (i, slot) in ts.iter_mut().enumerate() {
        *slot = po.get(33 + i as u32).unwrap();
    }

    let mut seq = [0u8; 4];
    for (i, slot) in seq.iter_mut().enumerate() {
        *slot = po.get(41 + i as u32).unwrap();
    }

    Attestation {
        result: solvent,
        timestamp: u64::from_be_bytes(ts),
        root: BytesN::from_array(env, &root),
        prover,
        reserve_sequence: u32::from_be_bytes(seq),
    }
}

#[cfg(test)]
mod test;
