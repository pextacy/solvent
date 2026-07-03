#![no_std]
//! Solvent issuer gate (example).
//!
//! A minimal Soroban contract that demonstrates the Solvent attestation **doing
//! real work on-chain**: it only lets an issuer mint while Solvent's verifier
//! contract currently attests solvency (`R >= L`), and while that attestation is
//! fresh. The proof is on the critical path of issuance — if the latest proof is
//! missing, reports insolvency, or is stale, `mint` reverts and no new units are
//! created.
//!
//! This is the consumer side of Solvent: the verifier contract is the source of
//! truth, and any number of contracts can gate real value movement on its
//! `latest()` attestation. The token accounting here is a deliberately minimal
//! supply counter — the point is the gate, not a full token implementation.

use soroban_sdk::{
    contract, contractclient, contracterror, contractevent, contractimpl, contracttype, Address,
    BytesN, Env,
};

/// Mirror of the Solvent verifier contract's `Attestation`. The field names and
/// types must match exactly so the cross-contract client can decode `latest()`:
/// Soroban serializes a `contracttype` struct by field name, so this is what binds
/// the gate to Solvent's real return value.
#[contracttype]
#[derive(Clone)]
pub struct Attestation {
    pub result: bool,
    pub timestamp: u64,
    pub root: BytesN<32>,
    pub prover: Address,
    pub reserve_sequence: u32,
}

/// Cross-contract client for the Solvent verifier contract. The gate needs only
/// `latest()`; the real contract returns `None` until the first attestation.
#[contractclient(name = "SolventClient")]
pub trait SolventInterface {
    fn latest(env: Env) -> Option<Attestation>;
}

#[contracterror]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Error {
    /// The gate has no configured Solvent contract (not constructed).
    NotInitialized = 1,
    /// Solvent has written no attestation yet — nothing to gate on.
    NoAttestation = 2,
    /// The latest attestation reports reserves do NOT cover liabilities.
    NotSolvent = 3,
    /// The latest attestation is older than the configured freshness window.
    StaleAttestation = 4,
    /// Mint amount must be positive.
    InvalidAmount = 5,
    /// The attestation is dated in the future beyond the allowed clock skew —
    /// treated as invalid rather than maximally fresh.
    FutureAttestation = 6,
    /// Transfer/burn amount exceeds the holder's balance.
    InsufficientBalance = 7,
}

/// Clock-skew allowance (seconds) for the attestation timestamp. A timestamp is
/// prover-supplied (the zkVM has no clock), so a far-future stamp would make the
/// freshness check `now.saturating_sub(ts)` clamp to 0 and pass forever. Anything
/// beyond this small allowance is rejected as a future-dated attestation.
const MAX_CLOCK_SKEW: u64 = 300;

/// Emitted on every gated mint. Binds the minted units to the exact attestation
/// root they were allowed against. Topic: `("mint",)`.
#[contractevent(topics = ["mint"], data_format = "map")]
pub struct Minted {
    pub to: Address,
    pub amount: i128,
    pub total: i128,
    pub root: BytesN<32>,
}

/// Emitted on every holder-to-holder transfer. Topic: `("transfer",)`.
#[contractevent(topics = ["transfer"], data_format = "map")]
pub struct Transferred {
    pub from: Address,
    pub to: Address,
    pub amount: i128,
}

/// Emitted on every burn (supply reduction). Topic: `("burn",)`.
#[contractevent(topics = ["burn"], data_format = "map")]
pub struct Burned {
    pub from: Address,
    pub amount: i128,
    pub total: i128,
}

#[contracttype]
enum DataKey {
    /// Address of the Solvent verifier contract to read `latest()` from.
    Solvent,
    /// The issuer authorized to `mint`. Only this address can create new units;
    /// the solvency gate decides *whether* a mint is allowed, the issuer decides
    /// *who* may request one.
    Issuer,
    /// Freshness window in seconds. 0 disables the check.
    MaxAge,
    /// Total units minted through this gate (the token's total supply).
    Minted,
    /// Per-holder token balance.
    Balance(Address),
}

#[contract]
pub struct SolventGate;

#[contractimpl]
impl SolventGate {
    /// Pin the Solvent verifier contract this gate reads, the `issuer` authorized
    /// to mint, and the freshness window (seconds) an attestation may be before
    /// `mint` rejects it. `max_age == 0` disables the freshness check.
    pub fn __constructor(env: Env, solvent: Address, issuer: Address, max_age: u64) {
        let s = env.storage().instance();
        s.set(&DataKey::Solvent, &solvent);
        s.set(&DataKey::Issuer, &issuer);
        s.set(&DataKey::MaxAge, &max_age);
        s.set(&DataKey::Minted, &0i128);
    }

    /// Mint `amount` units to `to` — but only when (a) the pinned issuer authorizes
    /// the call, and (b) Solvent's latest attestation currently proves solvency and
    /// is fresh. Returns the new total minted.
    ///
    /// Two independent controls: the issuer's `require_auth` stops anyone but the
    /// issuer from creating units (without it, any account could inflate supply
    /// while an attestation happens to be solvent), and the cross-contract read of
    /// Solvent's `latest()` keeps the proof on the critical path — a missing,
    /// insolvent, or stale attestation reverts the mint, so even the issuer cannot
    /// create units the reserves don't provably cover.
    pub fn mint(env: Env, to: Address, amount: i128) -> Result<i128, Error> {
        let s = env.storage().instance();
        // Only the pinned issuer may request a mint. Authenticate before any work.
        let issuer: Address = s.get(&DataKey::Issuer).ok_or(Error::NotInitialized)?;
        issuer.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let solvent: Address = s.get(&DataKey::Solvent).ok_or(Error::NotInitialized)?;
        let max_age: u64 = s.get(&DataKey::MaxAge).unwrap_or(0);

        // The gate: read the proven solvency state from the verifier contract.
        let att = SolventClient::new(&env, &solvent)
            .latest()
            .ok_or(Error::NoAttestation)?;
        if !att.result {
            return Err(Error::NotSolvent);
        }
        if max_age != 0 {
            let now = env.ledger().timestamp();
            // A future-dated timestamp makes `now.saturating_sub(att.timestamp)`
            // clamp to 0, which would read as maximally fresh indefinitely. Reject
            // anything beyond a small clock-skew allowance so a prover cannot mint
            // forever on a far-future stamp.
            if att.timestamp > now.saturating_add(MAX_CLOCK_SKEW) {
                return Err(Error::FutureAttestation);
            }
            if now.saturating_sub(att.timestamp) > max_age {
                return Err(Error::StaleAttestation);
            }
        }

        let total: i128 = s.get(&DataKey::Minted).unwrap_or(0) + amount;
        s.set(&DataKey::Minted, &total);
        // Credit the recipient's token balance — this is a real (if minimal) token,
        // not just a supply counter, so minted units can then be transferred/burned.
        let bal = Self::balance(env.clone(), to.clone()) + amount;
        s.set(&DataKey::Balance(to.clone()), &bal);
        // Bind the minted units to the exact attestation root they were gated on.
        Minted {
            to,
            amount,
            total,
            root: att.root,
        }
        .publish(&env);
        Ok(total)
    }

    /// Token balance of `addr`.
    pub fn balance(env: Env, addr: Address) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::Balance(addr))
            .unwrap_or(0)
    }

    /// Transfer `amount` units from `from` to `to`. Requires `from`'s
    /// authorization. Mint is solvency-gated; ordinary transfers of
    /// already-issued units are not (the supply was already proven-backed when
    /// minted).
    pub fn transfer(env: Env, from: Address, to: Address, amount: i128) -> Result<(), Error> {
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let s = env.storage().instance();
        let from_bal = Self::balance(env.clone(), from.clone());
        if from_bal < amount {
            return Err(Error::InsufficientBalance);
        }
        let to_bal = Self::balance(env.clone(), to.clone());
        s.set(&DataKey::Balance(from.clone()), &(from_bal - amount));
        s.set(&DataKey::Balance(to.clone()), &(to_bal + amount));
        Transferred { from, to, amount }.publish(&env);
        Ok(())
    }

    /// Burn `amount` units held by `from`, reducing total supply. Requires
    /// `from`'s authorization. Returns the new total supply.
    pub fn burn(env: Env, from: Address, amount: i128) -> Result<i128, Error> {
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let s = env.storage().instance();
        let from_bal = Self::balance(env.clone(), from.clone());
        if from_bal < amount {
            return Err(Error::InsufficientBalance);
        }
        s.set(&DataKey::Balance(from.clone()), &(from_bal - amount));
        let total: i128 = s.get(&DataKey::Minted).unwrap_or(0) - amount;
        s.set(&DataKey::Minted, &total);
        Burned {
            from,
            amount,
            total,
        }
        .publish(&env);
        Ok(total)
    }

    /// The Solvent verifier contract this gate reads.
    pub fn solvent_contract(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Solvent).unwrap()
    }

    /// The issuer authorized to `mint` through this gate.
    pub fn issuer(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Issuer).unwrap()
    }

    /// Total units minted through this gate.
    pub fn total_minted(env: Env) -> i128 {
        env.storage().instance().get(&DataKey::Minted).unwrap_or(0)
    }

    /// The configured freshness window in seconds (0 = disabled).
    pub fn max_age(env: Env) -> u64 {
        env.storage().instance().get(&DataKey::MaxAge).unwrap_or(0)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::Env;

    // A stand-in Solvent contract exposing a settable `latest()`, so the gate can
    // be exercised against solvent / insolvent / missing / stale attestations
    // without deploying the real verifier.
    #[contract]
    pub struct MockSolvent;

    #[contracttype]
    enum MKey {
        Att,
    }

    #[contractimpl]
    impl MockSolvent {
        pub fn set(env: Env, att: Option<Attestation>) {
            env.storage().instance().set(&MKey::Att, &att);
        }
        pub fn latest(env: Env) -> Option<Attestation> {
            env.storage().instance().get(&MKey::Att).unwrap_or(None)
        }
    }

    fn make_att(env: &Env, result: bool, timestamp: u64) -> Attestation {
        Attestation {
            result,
            timestamp,
            root: BytesN::from_array(env, &[7u8; 32]),
            prover: Address::generate(env),
            reserve_sequence: 100,
        }
    }

    /// Wire a gate to a fresh mock Solvent, with the given freshness window. The
    /// issuer's authorization is mocked so the existing mint-flow tests exercise the
    /// solvency gate; the dedicated `mint_requires_issuer_auth` test omits the mock
    /// to prove the auth check is real.
    fn setup(env: &Env, max_age: u64) -> (SolventGateClient<'static>, MockSolventClient<'static>) {
        let mock_id = env.register(MockSolvent, ());
        let mock = MockSolventClient::new(env, &mock_id);
        let issuer = Address::generate(env);
        let gate_id = env.register(SolventGate, (mock_id.clone(), issuer, max_age));
        let gate = SolventGateClient::new(env, &gate_id);
        env.mock_all_auths();
        (gate, mock)
    }

    #[test]
    fn mint_succeeds_when_solvent_and_fresh() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 3_600);
        mock.set(&Some(make_att(&env, true, 9_000))); // 1000s old, window 3600s

        let to = Address::generate(&env);
        let total = gate.mint(&to, &500);
        assert_eq!(total, 500);
        assert_eq!(gate.mint(&to, &250), 750);
        assert_eq!(gate.total_minted(), 750);
    }

    #[test]
    fn mint_blocked_when_insolvent() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 0);
        mock.set(&Some(make_att(&env, false, 10_000))); // fresh but NOT solvent

        let to = Address::generate(&env);
        match gate.try_mint(&to, &500) {
            Err(Ok(e)) => assert_eq!(e, Error::NotSolvent),
            other => panic!("expected NotSolvent, got {other:?}"),
        }
        assert_eq!(gate.total_minted(), 0); // nothing minted
    }

    #[test]
    fn mint_blocked_when_no_attestation() {
        let env = Env::default();
        let (gate, _mock) = setup(&env, 0); // mock has no attestation set

        let to = Address::generate(&env);
        match gate.try_mint(&to, &500) {
            Err(Ok(e)) => assert_eq!(e, Error::NoAttestation),
            other => panic!("expected NoAttestation, got {other:?}"),
        }
    }

    #[test]
    fn mint_blocked_when_stale() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 1_000);
        mock.set(&Some(make_att(&env, true, 8_000))); // 2000s old, window 1000s

        let to = Address::generate(&env);
        match gate.try_mint(&to, &500) {
            Err(Ok(e)) => assert_eq!(e, Error::StaleAttestation),
            other => panic!("expected StaleAttestation, got {other:?}"),
        }
    }

    #[test]
    fn mint_blocked_when_future_dated_beyond_skew() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 1_000);
        // Far-future timestamp: without the skew guard `now.saturating_sub(ts)` is 0
        // and would read as maximally fresh forever.
        mock.set(&Some(make_att(&env, true, 20_000)));

        let to = Address::generate(&env);
        match gate.try_mint(&to, &500) {
            Err(Ok(e)) => assert_eq!(e, Error::FutureAttestation),
            other => panic!("expected FutureAttestation, got {other:?}"),
        }
        assert_eq!(gate.total_minted(), 0);
    }

    #[test]
    fn mint_allows_timestamp_within_skew() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 1_000);
        // 100s in the future — within MAX_CLOCK_SKEW (300s), so still accepted.
        mock.set(&Some(make_att(&env, true, 10_100)));

        let to = Address::generate(&env);
        assert_eq!(gate.mint(&to, &500), 500);
    }

    #[test]
    fn invalid_amount_is_rejected() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 0);
        mock.set(&Some(make_att(&env, true, 10_000)));

        let to = Address::generate(&env);
        for bad in [0i128, -5] {
            match gate.try_mint(&to, &bad) {
                Err(Ok(e)) => assert_eq!(e, Error::InvalidAmount),
                other => panic!("expected InvalidAmount for {bad}, got {other:?}"),
            }
        }
    }

    #[test]
    fn mint_credits_balance_and_transfer_moves_units() {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 0);
        mock.set(&Some(make_att(&env, true, 10_000)));

        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        gate.mint(&alice, &1_000);
        assert_eq!(gate.balance(&alice), 1_000);
        assert_eq!(gate.balance(&bob), 0);

        gate.transfer(&alice, &bob, &400);
        assert_eq!(gate.balance(&alice), 600);
        assert_eq!(gate.balance(&bob), 400);
        // Transfers move existing units; total supply is unchanged.
        assert_eq!(gate.total_minted(), 1_000);
    }

    #[test]
    fn transfer_rejects_overspend_and_nonpositive() {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 0);
        mock.set(&Some(make_att(&env, true, 10_000)));

        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        gate.mint(&alice, &100);
        match gate.try_transfer(&alice, &bob, &500) {
            Err(Ok(e)) => assert_eq!(e, Error::InsufficientBalance),
            other => panic!("expected InsufficientBalance, got {other:?}"),
        }
        match gate.try_transfer(&alice, &bob, &0) {
            Err(Ok(e)) => assert_eq!(e, Error::InvalidAmount),
            other => panic!("expected InvalidAmount, got {other:?}"),
        }
    }

    #[test]
    fn burn_reduces_balance_and_supply() {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let (gate, mock) = setup(&env, 0);
        mock.set(&Some(make_att(&env, true, 10_000)));

        let alice = Address::generate(&env);
        gate.mint(&alice, &1_000);
        let total = gate.burn(&alice, &300);
        assert_eq!(total, 700);
        assert_eq!(gate.balance(&alice), 700);
        assert_eq!(gate.total_minted(), 700);

        match gate.try_burn(&alice, &10_000) {
            Err(Ok(e)) => assert_eq!(e, Error::InsufficientBalance),
            other => panic!("expected InsufficientBalance, got {other:?}"),
        }
    }

    #[test]
    fn mint_requires_issuer_auth() {
        // Built manually WITHOUT `mock_all_auths`: the issuer never authorizes the
        // call, so even with a fresh, solvent attestation the mint must fail. This
        // is the regression guard for "anyone could mint while solvent".
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 10_000);
        let mock_id = env.register(MockSolvent, ());
        let mock = MockSolventClient::new(&env, &mock_id);
        let issuer = Address::generate(&env);
        let gate_id = env.register(SolventGate, (mock_id.clone(), issuer, 0u64));
        let gate = SolventGateClient::new(&env, &gate_id);
        mock.set(&Some(make_att(&env, true, 10_000))); // solvent + fresh

        let to = Address::generate(&env);
        // No issuer auth provided → the host rejects the call before any mint.
        assert!(gate.try_mint(&to, &500).is_err());
        assert_eq!(gate.total_minted(), 0);
    }
}
