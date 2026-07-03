//! Tests for the contract surface: construction + pinning, `submit` / `latest` /
//! `attestation`, administration (rotation / pause / admin transfer), inclusion,
//! and events.
//!
//! A mock verifier stands in for the deployed RISC Zero Stellar verifier: it
//! accepts iff the journal digest it is handed equals the one it was told to
//! expect, and traps otherwise — exactly the behavior `submit` relies on. That
//! lets these tests exercise the real contract logic (public-output binding,
//! parsing, storage, pinning) deterministically and offline. The real on-chain
//! verifier and a real Groth16 receipt are exercised by
//! `scripts/phase3/run_phase3.sh`.

// `assert_eq!(x, true/false)` reads more symmetrically than `assert!` for the
// many boolean-returning contract views these tests exercise.
#![allow(clippy::bool_assert_comparison)]

use super::*;
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events as _},
    vec, Address, Bytes, BytesN, Env, IntoVal,
};

/// Mock RISC Zero verifier. `verify` traps unless `journal` matches the value
/// configured via `set` — mirroring "the seal proves *this* journal or it
/// traps", which is what binds the public outputs to the receipt.
mod mock_verifier {
    use soroban_sdk::{contract, contractimpl, contracttype, Bytes, BytesN, Env};

    #[contracttype]
    pub enum Key {
        Expected,
    }

    #[contract]
    pub struct MockVerifier;

    #[contractimpl]
    impl MockVerifier {
        pub fn set(env: Env, expected: BytesN<32>) {
            env.storage().instance().set(&Key::Expected, &expected);
        }

        pub fn verify(env: Env, _seal: Bytes, _image_id: BytesN<32>, journal: BytesN<32>) {
            let expected: BytesN<32> = env
                .storage()
                .instance()
                .get(&Key::Expected)
                .expect("mock verifier not configured");
            if journal != expected {
                panic!("invalid proof: journal not bound to receipt");
            }
        }
    }
}

/// Build the canonical 45-byte journal: root(32) || solvent(1) || ts(8 BE) ||
/// reserve_sequence(4 BE).
fn outputs(env: &Env, root: [u8; 32], solvent: bool, ts: u64, seq: u32) -> Bytes {
    let mut o = [0u8; 45];
    o[0..32].copy_from_slice(&root);
    o[32] = solvent as u8;
    o[33..41].copy_from_slice(&ts.to_be_bytes());
    o[41..45].copy_from_slice(&seq.to_be_bytes());
    Bytes::from_array(env, &o)
}

struct Harness {
    env: Env,
    app: SolventContractClient<'static>,
    admin: Address,
    verifier: Address,
    prover: Address,
    image_id: BytesN<32>,
    seal: Bytes,
}

impl Harness {
    fn new() -> Self {
        let env = Env::default();
        env.mock_all_auths();

        let verifier = env.register(mock_verifier::MockVerifier, ());
        let admin = Address::generate(&env);
        let image_id = BytesN::from_array(&env, &[0xbb; 32]);
        // The contract pins admin + verifier + image id at construction.
        let app_id = env.register(
            SolventContract,
            (admin.clone(), verifier.clone(), image_id.clone()),
        );
        let app = SolventContractClient::new(&env, &app_id);

        let prover = Address::generate(&env);
        let seal = Bytes::from_array(&env, &[0xaa; 8]);

        Harness {
            env,
            app,
            admin,
            verifier,
            prover,
            image_id,
            seal,
        }
    }

    /// Configure the mock verifier to accept exactly the digest of `po`.
    fn expect_binding(&self, po: &Bytes) {
        let digest = self.env.crypto().sha256(po).to_bytes();
        let mock = mock_verifier::MockVerifierClient::new(&self.env, &self.verifier);
        mock.set(&digest);
    }

    /// `submit` against the pinned verifier/image id.
    fn submit(&self, po: &Bytes) -> u32 {
        self.app.submit(&self.seal, po, &self.prover)
    }
}

#[test]
fn version_is_invocable() {
    let h = Harness::new();
    assert_eq!(h.app.version(), 1);
}

#[test]
fn construction_pins_config() {
    let h = Harness::new();
    let cfg = h.app.config();
    assert_eq!(cfg.admin, h.admin);
    assert_eq!(cfg.verifier, h.verifier);
    assert_eq!(cfg.image_id, h.image_id);
    assert_eq!(cfg.paused, false);
    assert_eq!(h.app.admin(), h.admin);
    assert_eq!(h.app.verifier(), h.verifier);
    assert_eq!(h.app.image_id(), h.image_id);
    assert_eq!(h.app.paused(), false);
}

#[test]
fn latest_is_empty_before_submit() {
    let h = Harness::new();
    assert_eq!(h.app.latest(), None);
    assert_eq!(h.app.count(), 0);
}

#[test]
fn submit_stores_and_latest_returns_it() {
    let h = Harness::new();
    let root = [7u8; 32];
    let po = outputs(&h.env, root, true, 1_700_000_000, 42);
    h.expect_binding(&po);

    let id = h.submit(&po);
    assert_eq!(id, 0);
    assert_eq!(h.app.count(), 1);

    let expected = Attestation {
        result: true,
        timestamp: 1_700_000_000,
        root: BytesN::from_array(&h.env, &root),
        prover: h.prover.clone(),
        reserve_sequence: 42,
    };
    assert_eq!(h.app.latest(), Some(expected.clone()));
    assert_eq!(h.app.attestation(&0), Some(expected));
    assert_eq!(h.app.attestation(&1), None);
}

#[test]
fn submit_emits_event() {
    let h = Harness::new();
    let root = [9u8; 32];
    let po = outputs(&h.env, root, true, 1_700_000_000, 5);
    h.expect_binding(&po);
    h.submit(&po);

    // The contract published exactly one `submit` event carrying the record:
    // topics ("submit", id=0), data [result, root, prover, reserve_sequence, ts].
    let app_events = h.env.events().all().filter_by_contract(&h.app.address);
    let expected = vec![
        &h.env,
        (
            h.app.address.clone(),
            (symbol_short!("submit"), 0u32).into_val(&h.env),
            (
                true,
                BytesN::from_array(&h.env, &root),
                h.prover.clone(),
                5u32,
                1_700_000_000u64,
            )
                .into_val(&h.env),
        ),
    ];
    assert_eq!(app_events, expected);
}

#[test]
fn submit_preserves_solvency_result_false() {
    let h = Harness::new();
    let po = outputs(&h.env, [1u8; 32], false, 5, 9);
    h.expect_binding(&po);
    h.submit(&po);
    assert_eq!(h.app.latest().unwrap().result, false);
}

#[test]
fn second_submit_increments_id_and_updates_latest() {
    let h = Harness::new();

    let po0 = outputs(&h.env, [1u8; 32], true, 100, 1);
    h.expect_binding(&po0);
    let id0 = h.submit(&po0);

    let po1 = outputs(&h.env, [2u8; 32], true, 200, 2);
    h.expect_binding(&po1);
    let id1 = h.submit(&po1);

    assert_eq!((id0, id1), (0, 1));
    assert_eq!(h.app.count(), 2);
    assert_eq!(h.app.latest().unwrap().timestamp, 200);
    assert_eq!(h.app.attestation(&0).unwrap().timestamp, 100);
    assert_eq!(h.app.attestation(&1).unwrap().timestamp, 200);
}

#[test]
fn invalid_receipt_is_rejected_and_stores_nothing() {
    let h = Harness::new();
    let po = outputs(&h.env, [7u8; 32], true, 1, 1);
    // Mock expects a *different* digest, so the verifier cross-call traps.
    let wrong = BytesN::from_array(&h.env, &[0u8; 32]);
    let mock = mock_verifier::MockVerifierClient::new(&h.env, &h.verifier);
    mock.set(&wrong);

    let res = h.app.try_submit(&h.seal, &po, &h.prover);
    assert!(res.is_err());
    assert_eq!(h.app.latest(), None);
    assert_eq!(h.app.count(), 0);
}

#[test]
fn duplicate_submission_is_rejected_as_replay() {
    let h = Harness::new();
    let po = outputs(&h.env, [3u8; 32], true, 123, 7);
    h.expect_binding(&po);

    // First submission of this proof stores normally.
    assert_eq!(h.submit(&po), 0);
    assert_eq!(h.app.count(), 1);

    // Re-feeding the exact same verified seal + public outputs is rejected as a
    // replay: nothing new is stored and latest() is unchanged. This is what stops
    // a public, already-verified proof from being replayed to mint a duplicate
    // attestation or reset latest() to stale data.
    let res = h.app.try_submit(&h.seal, &po, &h.prover);
    assert!(res.is_err());
    assert_eq!(h.app.count(), 1);
    assert_eq!(h.app.latest().unwrap().timestamp, 123);

    // A genuinely different proof (new journal) still goes through.
    let po2 = outputs(&h.env, [4u8; 32], true, 200, 8);
    h.expect_binding(&po2);
    assert_eq!(h.submit(&po2), 1);
    assert_eq!(h.app.count(), 2);
}

#[test]
fn tampered_public_outputs_break_the_binding() {
    let h = Harness::new();
    // Bind the verifier to the genuine outputs...
    let genuine = outputs(&h.env, [7u8; 32], true, 1_700_000_000, 42);
    h.expect_binding(&genuine);

    // ...then submit tampered outputs (root flipped). The contract sha256s the
    // tampered bytes, producing a digest the verifier does not accept.
    let tampered = outputs(&h.env, [8u8; 32], true, 1_700_000_000, 42);
    let res = h.app.try_submit(&h.seal, &tampered, &h.prover);
    assert!(res.is_err());
    assert_eq!(h.app.latest(), None);
}

#[test]
fn malformed_public_outputs_length_is_rejected() {
    let h = Harness::new();
    let short = Bytes::from_array(&h.env, &[0u8; 44]);
    let res = h.app.try_submit(&h.seal, &short, &h.prover);
    match res {
        Err(Ok(e)) => assert_eq!(e, Error::BadPublicOutputs.into()),
        other => panic!("expected BadPublicOutputs, got {other:?}"),
    }
    assert_eq!(h.app.count(), 0);
}

// ------------------------------ administration -----------------------------

#[test]
fn pause_blocks_submit_and_unpause_restores_it() {
    let h = Harness::new();
    let po = outputs(&h.env, [3u8; 32], true, 10, 1);
    h.expect_binding(&po);

    h.app.pause();
    assert_eq!(h.app.paused(), true);
    let res = h.app.try_submit(&h.seal, &po, &h.prover);
    match res {
        Err(Ok(e)) => assert_eq!(e, Error::Paused.into()),
        other => panic!("expected Paused, got {other:?}"),
    }
    assert_eq!(h.app.count(), 0);

    h.app.unpause();
    assert_eq!(h.app.paused(), false);
    let id = h.submit(&po);
    assert_eq!(id, 0);
    assert_eq!(h.app.count(), 1);
}

#[test]
fn set_verifier_rotates_the_pinned_verifier() {
    let h = Harness::new();

    // Stand up a second mock verifier and rotate to it; submit then verifies
    // against the new one (the old one is never consulted).
    let new_verifier = h.env.register(mock_verifier::MockVerifier, ());
    h.app.set_verifier(&new_verifier);
    assert_eq!(h.app.verifier(), new_verifier);

    let po = outputs(&h.env, [4u8; 32], true, 11, 2);
    let digest = h.env.crypto().sha256(&po).to_bytes();
    mock_verifier::MockVerifierClient::new(&h.env, &new_verifier).set(&digest);

    let id = h.submit(&po);
    assert_eq!(id, 0);
    assert_eq!(
        h.app.latest().unwrap().root,
        BytesN::from_array(&h.env, &[4u8; 32])
    );
}

#[test]
fn set_image_id_rotates_the_pinned_image_id() {
    let h = Harness::new();
    let new_image = BytesN::from_array(&h.env, &[0xcc; 32]);
    h.app.set_image_id(&new_image);
    assert_eq!(h.app.image_id(), new_image);
}

#[test]
fn set_admin_transfers_administration() {
    let h = Harness::new();
    let new_admin = Address::generate(&h.env);
    h.app.set_admin(&new_admin);
    assert_eq!(h.app.admin(), new_admin);
    // The new admin can drive admin-only calls (auth is mocked for all).
    h.app.pause();
    assert_eq!(h.app.paused(), true);
}

#[test]
fn admin_calls_require_authorization() {
    let env = Env::default();
    // No mock_all_auths here: admin-only calls must fail without admin auth.
    let verifier = env.register(mock_verifier::MockVerifier, ());
    let admin = Address::generate(&env);
    let image_id = BytesN::from_array(&env, &[0xbb; 32]);
    let app_id = env.register(SolventContract, (admin, verifier.clone(), image_id));
    let app = SolventContractClient::new(&env, &app_id);

    let res = app.try_pause();
    assert!(res.is_err(), "pause without admin auth must fail");
    assert_eq!(app.paused(), false);

    let res = app.try_set_verifier(&verifier);
    assert!(res.is_err(), "set_verifier without admin auth must fail");
}

// --------------------------- Phase 5: inclusion ----------------------------

use solvent_crypto::{build_levels, build_root, inclusion_path, Poseidon2};
use soroban_sdk::Vec as SVec;

/// Submit an attestation whose root is `root`, so `latest()` returns it. Reuses
/// the real `submit` path (binding + parsing), just with a chosen root.
fn submit_root(h: &Harness, root: [u8; 32]) {
    let po = outputs(&h.env, root, true, 1_700_000_000, 7);
    h.expect_binding(&po);
    h.submit(&po);
}

/// Convert a crypto inclusion path into the contract's `Vec<InclusionStep>`.
fn to_contract_path(env: &Env, path: &[solvent_crypto::PathStep]) -> SVec<InclusionStep> {
    let mut v = SVec::new(env);
    for s in path {
        v.push_back(InclusionStep {
            sibling_hash: BytesN::from_array(env, &s.sibling_hash),
            sibling_sum: s.sibling_sum,
            current_is_left: s.current_is_left,
        });
    }
    v
}

#[test]
fn check_inclusion_is_false_before_any_attestation() {
    let h = Harness::new();
    let empty: SVec<InclusionStep> = SVec::new(&h.env);
    assert_eq!(h.app.check_inclusion(&1u64, &10u64, &empty), false);
}

#[test]
fn included_leaf_returns_true_excluded_returns_false() {
    let h = Harness::new();

    // A generated leaf set (non-power-of-two to exercise zero padding).
    let leaves: [(u64, u64); 5] = [(0, 5), (1, 7), (2, 11), (3, 13), (4, 17)];
    let pos = Poseidon2::new();
    let (root, _l) = build_root(&pos, &leaves);
    let levels = build_levels(&pos, &leaves);

    submit_root(&h, root);
    assert_eq!(
        h.app.latest().unwrap().root,
        BytesN::from_array(&h.env, &root)
    );

    // Every committed leaf resolves to the attested root — via latest() and via
    // the specific attestation id (0).
    for (i, (id, bal)) in leaves.iter().enumerate() {
        let path = inclusion_path(&levels, i).unwrap();
        let cpath = to_contract_path(&h.env, &path);
        assert_eq!(
            h.app.check_inclusion(id, bal, &cpath),
            true,
            "leaf {i} should be included"
        );
        assert_eq!(
            h.app.check_inclusion_at(&0u32, id, bal, &cpath),
            true,
            "leaf {i} should be included at attestation 0"
        );
    }

    // A wrong balance on a real leaf's path is rejected.
    let path0 = inclusion_path(&levels, 0).unwrap();
    let cpath0 = to_contract_path(&h.env, &path0);
    assert_eq!(h.app.check_inclusion(&0u64, &6u64, &cpath0), false);

    // An excluded leaf (id/balance never committed) is rejected.
    assert_eq!(h.app.check_inclusion(&999u64, &123u64, &cpath0), false);

    // A nonexistent attestation id yields false (never traps).
    assert_eq!(
        h.app.check_inclusion_at(&7u32, &0u64, &5u64, &cpath0),
        false
    );
}

#[test]
fn poseidon2_reproduces_shared_test_vector() {
    // The contract obtains Poseidon2 from solvent_crypto, so it reproduces the
    // shared build-blocking test vector by construction — the documented guard
    // that the contract's hash equals the guest's.
    let pos = Poseidon2::new();
    let h = pos.hash2(
        solvent_crypto::fr_from_be_bytes(&{
            let mut b = [0u8; 32];
            b[31] = 1;
            b
        }),
        solvent_crypto::fr_from_be_bytes(&{
            let mut b = [0u8; 32];
            b[31] = 2;
            b
        }),
    );
    assert_eq!(
        solvent_crypto::fr_to_be_bytes(&h),
        solvent_crypto::test_vector()
    );
}

// ------------------------- attestation storage / ids -----------------------

#[test]
fn count_increments_across_many_submits() {
    let h = Harness::new();
    for i in 0..5u32 {
        let po = outputs(&h.env, [i as u8 + 1; 32], true, 100 + i as u64, i);
        h.expect_binding(&po);
        assert_eq!(h.submit(&po), i);
    }
    assert_eq!(h.app.count(), 5);
}

#[test]
fn every_attestation_retrievable_by_id() {
    let h = Harness::new();
    for i in 0..4u32 {
        let po = outputs(&h.env, [i as u8 + 1; 32], true, 1000 + i as u64, i * 2);
        h.expect_binding(&po);
        h.submit(&po);
    }
    for i in 0..4u32 {
        let att = h.app.attestation(&i).unwrap();
        assert_eq!(att.timestamp, 1000 + i as u64);
        assert_eq!(att.reserve_sequence, i * 2);
        assert_eq!(att.root, BytesN::from_array(&h.env, &[i as u8 + 1; 32]));
    }
    assert_eq!(h.app.attestation(&4), None);
}

#[test]
fn latest_reflects_most_recent() {
    let h = Harness::new();
    for i in 0..3u32 {
        let po = outputs(&h.env, [i as u8 + 1; 32], true, 500 + i as u64, i);
        h.expect_binding(&po);
        h.submit(&po);
    }
    let latest = h.app.latest().unwrap();
    assert_eq!(latest.timestamp, 502);
    assert_eq!(latest.root, BytesN::from_array(&h.env, &[3u8; 32]));
}

#[test]
fn prover_is_recorded_per_submission() {
    let h = Harness::new();
    let po = outputs(&h.env, [1u8; 32], true, 1, 1);
    h.expect_binding(&po);
    let other = Address::generate(&h.env);
    let id = h.app.submit(&h.seal, &po, &other);
    assert_eq!(h.app.attestation(&id).unwrap().prover, other);
}

#[test]
fn reserve_sequence_boundaries_parse() {
    let h = Harness::new();
    for seq in [0u32, 1, u32::MAX] {
        let po = outputs(&h.env, [seq as u8; 32], true, 7, seq);
        h.expect_binding(&po);
        let id = h.submit(&po);
        assert_eq!(h.app.attestation(&id).unwrap().reserve_sequence, seq);
    }
}

#[test]
fn timestamp_max_parses() {
    let h = Harness::new();
    let po = outputs(&h.env, [1u8; 32], true, u64::MAX, 0);
    h.expect_binding(&po);
    h.submit(&po);
    assert_eq!(h.app.latest().unwrap().timestamp, u64::MAX);
}

#[test]
fn root_all_ff_roundtrips_through_storage() {
    let h = Harness::new();
    let po = outputs(&h.env, [0xff; 32], true, 1, 1);
    h.expect_binding(&po);
    h.submit(&po);
    assert_eq!(
        h.app.latest().unwrap().root,
        BytesN::from_array(&h.env, &[0xff; 32])
    );
}

// ------------------------------ malformed input ----------------------------

#[test]
fn malformed_public_outputs_too_long_is_rejected() {
    let h = Harness::new();
    let long = Bytes::from_array(&h.env, &[0u8; 46]);
    let res = h.app.try_submit(&h.seal, &long, &h.prover);
    match res {
        Err(Ok(e)) => assert_eq!(e, Error::BadPublicOutputs.into()),
        other => panic!("expected BadPublicOutputs, got {other:?}"),
    }
    assert_eq!(h.app.count(), 0);
}

#[test]
fn malformed_public_outputs_empty_is_rejected() {
    let h = Harness::new();
    let empty = Bytes::new(&h.env);
    let res = h.app.try_submit(&h.seal, &empty, &h.prover);
    match res {
        Err(Ok(e)) => assert_eq!(e, Error::BadPublicOutputs.into()),
        other => panic!("expected BadPublicOutputs, got {other:?}"),
    }
}

// --------------------------- events on config calls ------------------------

#[test]
fn set_verifier_emits_event() {
    let h = Harness::new();
    let new_verifier = h.env.register(mock_verifier::MockVerifier, ());
    h.app.set_verifier(&new_verifier);
    let events = h.env.events().all().filter_by_contract(&h.app.address);
    let expected = vec![
        &h.env,
        (
            h.app.address.clone(),
            (symbol_short!("config"), symbol_short!("verifier")).into_val(&h.env),
            new_verifier.into_val(&h.env),
        ),
    ];
    assert_eq!(events, expected);
}

#[test]
fn set_image_id_emits_event() {
    let h = Harness::new();
    let new_image = BytesN::from_array(&h.env, &[0xcc; 32]);
    h.app.set_image_id(&new_image);
    let events = h.env.events().all().filter_by_contract(&h.app.address);
    let expected = vec![
        &h.env,
        (
            h.app.address.clone(),
            (symbol_short!("config"), symbol_short!("image_id")).into_val(&h.env),
            new_image.into_val(&h.env),
        ),
    ];
    assert_eq!(events, expected);
}

#[test]
fn set_admin_emits_event() {
    let h = Harness::new();
    let new_admin = Address::generate(&h.env);
    h.app.set_admin(&new_admin);
    let events = h.env.events().all().filter_by_contract(&h.app.address);
    let expected = vec![
        &h.env,
        (
            h.app.address.clone(),
            (symbol_short!("config"), symbol_short!("admin")).into_val(&h.env),
            new_admin.into_val(&h.env),
        ),
    ];
    assert_eq!(events, expected);
}

#[test]
fn pause_and_unpause_emit_events() {
    let h = Harness::new();
    // The test env surfaces only the most recent invocation's events, so assert
    // each call's event right after it fires.
    h.app.pause();
    let after_pause = h.env.events().all().filter_by_contract(&h.app.address);
    assert_eq!(
        after_pause,
        vec![
            &h.env,
            (
                h.app.address.clone(),
                (symbol_short!("config"), symbol_short!("paused")).into_val(&h.env),
                true.into_val(&h.env),
            ),
        ]
    );

    h.app.unpause();
    let after_unpause = h.env.events().all().filter_by_contract(&h.app.address);
    assert_eq!(
        after_unpause,
        vec![
            &h.env,
            (
                h.app.address.clone(),
                (symbol_short!("config"), symbol_short!("paused")).into_val(&h.env),
                false.into_val(&h.env),
            ),
        ]
    );
}

#[test]
fn submit_false_result_event_reflects_false() {
    let h = Harness::new();
    let po = outputs(&h.env, [2u8; 32], false, 9, 3);
    h.expect_binding(&po);
    h.submit(&po);
    let events = h.env.events().all().filter_by_contract(&h.app.address);
    let expected = vec![
        &h.env,
        (
            h.app.address.clone(),
            (symbol_short!("submit"), 0u32).into_val(&h.env),
            (
                false,
                BytesN::from_array(&h.env, &[2u8; 32]),
                h.prover.clone(),
                3u32,
                9u64,
            )
                .into_val(&h.env),
        ),
    ];
    assert_eq!(events, expected);
}

// ------------------------------ admin auth gating --------------------------

#[test]
fn admin_only_calls_all_fail_without_auth() {
    let env = Env::default();
    let verifier = env.register(mock_verifier::MockVerifier, ());
    let admin = Address::generate(&env);
    let image_id = BytesN::from_array(&env, &[0xbb; 32]);
    let app_id = env.register(SolventContract, (admin, verifier.clone(), image_id.clone()));
    let app = SolventContractClient::new(&env, &app_id);

    assert!(app.try_pause().is_err());
    assert!(app.try_unpause().is_err());
    assert!(app.try_set_verifier(&verifier).is_err());
    assert!(app.try_set_image_id(&image_id).is_err());
    assert!(app.try_set_admin(&Address::generate(&env)).is_err());
    // None of them mutated state.
    assert_eq!(app.paused(), false);
    assert_eq!(app.verifier(), verifier);
}

#[test]
fn set_admin_requires_new_admin_auth() {
    use soroban_sdk::{
        testutils::{Address as _, MockAuth, MockAuthInvoke},
        IntoVal,
    };
    let env = Env::default();
    let verifier = env.register(mock_verifier::MockVerifier, ());
    let admin = Address::generate(&env);
    let image_id = BytesN::from_array(&env, &[0xbb; 32]);
    let app_id = env.register(SolventContract, (admin.clone(), verifier, image_id));
    let app = SolventContractClient::new(&env, &app_id);

    let new_admin = Address::generate(&env);
    // Only the CURRENT admin authorizes — the incoming admin does not. The
    // two-sided requirement must then reject the transfer.
    let res = app
        .mock_auths(&[MockAuth {
            address: &admin,
            invoke: &MockAuthInvoke {
                contract: &app.address,
                fn_name: "set_admin",
                args: (new_admin.clone(),).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_set_admin(&new_admin);
    assert!(
        res.is_err(),
        "transfer without the new admin's auth must fail"
    );
    assert_eq!(
        app.admin(),
        admin,
        "admin unchanged after rejected transfer"
    );
}

// ------------------------------ rotation behavior --------------------------

#[test]
fn config_reflects_rotations() {
    let h = Harness::new();
    let new_verifier = h.env.register(mock_verifier::MockVerifier, ());
    let new_image = BytesN::from_array(&h.env, &[0xee; 32]);
    h.app.set_verifier(&new_verifier);
    h.app.set_image_id(&new_image);
    let cfg = h.app.config();
    assert_eq!(cfg.verifier, new_verifier);
    assert_eq!(cfg.image_id, new_image);
}

#[test]
fn pause_is_idempotent() {
    let h = Harness::new();
    h.app.pause();
    h.app.pause();
    assert_eq!(h.app.paused(), true);
    let po = outputs(&h.env, [1u8; 32], true, 1, 1);
    h.expect_binding(&po);
    assert!(h.app.try_submit(&h.seal, &po, &h.prover).is_err());
    assert_eq!(h.app.count(), 0);
}

// --------------------------- inclusion edge cases --------------------------

#[test]
fn check_inclusion_single_leaf_empty_path() {
    let h = Harness::new();
    let pos = Poseidon2::new();
    let (root, _) = build_root(&pos, &[(0, 77)]);
    submit_root(&h, root);
    // A single-leaf tree's root IS the leaf hash; the path is empty.
    let empty: SVec<InclusionStep> = SVec::new(&h.env);
    assert_eq!(h.app.check_inclusion(&0u64, &77u64, &empty), true);
    // Wrong balance with the empty path is false.
    assert_eq!(h.app.check_inclusion(&0u64, &78u64, &empty), false);
}

#[test]
fn check_inclusion_overflow_path_is_false_not_trap() {
    let h = Harness::new();
    submit_root(&h, [5u8; 32]);
    // A step whose sum overflows u64 must yield false, never trap.
    let mut path: SVec<InclusionStep> = SVec::new(&h.env);
    path.push_back(InclusionStep {
        sibling_hash: BytesN::from_array(&h.env, &[1u8; 32]),
        sibling_sum: u64::MAX,
        current_is_left: true,
    });
    assert_eq!(h.app.check_inclusion(&0u64, &u64::MAX, &path), false);
}

#[test]
fn check_inclusion_tampered_sibling_and_side_are_false() {
    let h = Harness::new();
    let leaves: [(u64, u64); 4] = [(0, 5), (1, 7), (2, 11), (3, 13)];
    let pos = Poseidon2::new();
    let (root, _) = build_root(&pos, &leaves);
    let levels = build_levels(&pos, &leaves);
    submit_root(&h, root);

    // Genuine path resolves true.
    let path = inclusion_path(&levels, 0).unwrap();
    assert_eq!(
        h.app
            .check_inclusion(&0u64, &5u64, &to_contract_path(&h.env, &path)),
        true
    );

    // Tampered sibling hash -> false.
    let mut t = path.clone();
    t[0].sibling_hash[0] ^= 0xff;
    assert_eq!(
        h.app
            .check_inclusion(&0u64, &5u64, &to_contract_path(&h.env, &t)),
        false
    );

    // Flipped side flag -> false.
    let mut s = path.clone();
    s[0].current_is_left = !s[0].current_is_left;
    assert_eq!(
        h.app
            .check_inclusion(&0u64, &5u64, &to_contract_path(&h.env, &s)),
        false
    );
}

#[test]
fn check_inclusion_at_uses_historical_root() {
    let h = Harness::new();
    let pos = Poseidon2::new();

    // Attestation 0 commits tree A; attestation 1 commits a different tree B.
    let leaves_a: [(u64, u64); 4] = [(0, 5), (1, 7), (2, 11), (3, 13)];
    let leaves_b: [(u64, u64); 4] = [(0, 100), (1, 200), (2, 300), (3, 400)];
    let (root_a, _) = build_root(&pos, &leaves_a);
    let (root_b, _) = build_root(&pos, &leaves_b);
    let levels_a = build_levels(&pos, &leaves_a);

    submit_root(&h, root_a); // id 0
    submit_root(&h, root_b); // id 1, now latest

    let path_a = to_contract_path(&h.env, &inclusion_path(&levels_a, 0).unwrap());

    // The leaf belongs to tree A: included at attestation 0...
    assert_eq!(h.app.check_inclusion_at(&0u32, &0u64, &5u64, &path_a), true);
    // ...but NOT against the latest (tree B)...
    assert_eq!(h.app.check_inclusion(&0u64, &5u64, &path_a), false);
    // ...nor against attestation 1 explicitly.
    assert_eq!(
        h.app.check_inclusion_at(&1u32, &0u64, &5u64, &path_a),
        false
    );
}

#[test]
fn check_inclusion_at_nonexistent_attestation_is_false() {
    let h = Harness::new();
    submit_root(&h, [1u8; 32]);
    let empty: SVec<InclusionStep> = SVec::new(&h.env);
    assert_eq!(
        h.app.check_inclusion_at(&99u32, &0u64, &5u64, &empty),
        false
    );
}

#[test]
fn version_is_one() {
    let h = Harness::new();
    assert_eq!(h.app.version(), 1);
}
