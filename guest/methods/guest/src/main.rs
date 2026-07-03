//! Solvent guest program (RISC Zero zkVM) — the zero-knowledge core.
//!
//! Proves: every customer balance is non-negative, the Poseidon2 Merkle-sum tree
//! commits the whole set with root sum `L`, and the reserve total `R` covers `L`
//! — without revealing individual balances, `L`, or `R`.
//!
//! Public outputs (journal): commitment root, solvency result, timestamp, and
//! the reserve ledger sequence. `L` and `R` stay private.

use risc0_zkvm::guest::env;
use solvent_crypto::{build_root, GuestInput, Poseidon2, PublicOutputs};

fn main() {
    let input: GuestInput = env::read();

    // Reject an empty ledger: with no entries `build_root` yields root = 0 and
    // liability = 0, so `R >= 0` trivially holds and a directly-crafted input
    // could mint a vacuous "solvent" proof committing the zero root. The host's
    // `read_ledger` already refuses empty files; this closes the same hole at the
    // circuit boundary so the guarantee does not depend on the caller.
    assert!(!input.ledger.is_empty(), "ledger must not be empty");

    let pos = Poseidon2::new();

    let mut leaves = Vec::with_capacity(input.ledger.len());
    let mut liability: u64 = 0;
    // Strictly-increasing id constraint: in-circuit proof of set integrity.
    // Requiring each id > the previous proves ids are UNIQUE (no duplicated or
    // cloned account padding the set) AND fixes a canonical entry ordering,
    // closing the "duplicate account" weakness of a naive proof-of-liabilities.
    // It does NOT prove completeness: the circuit can only attest to the leaves it
    // is given, so an OMITTED customer is caught socially, by each customer running
    // the inclusion check against the published root. The host feeds entries in this order — its
    // `read_ledger` assigns `id = data-row index` (0, 1, 2, ...) — so valid
    // proofs are never broken by this assert; only a tampered, out-of-order, or
    // duplicate-id ledger fails here. The first entry has no predecessor.
    let mut prev_id: Option<u64> = None;
    for e in &input.ledger {
        if let Some(p) = prev_id {
            assert!(
                e.id > p,
                "entry ids must be strictly increasing (unique + sorted)"
            );
        }
        prev_id = Some(e.id);

        // Non-negative leaf constraint — the defense against liability
        // under-reporting. A negative leaf makes proving fail here.
        assert!(e.balance >= 0, "negative leaf balance");
        let bal = e.balance as u64;
        liability = liability.checked_add(bal).expect("liability sum overflow");
        leaves.push((e.id, bal));
    }

    // Build the commitment; the root sum must equal the summed liabilities.
    let (root, root_sum) = build_root(&pos, &leaves);
    assert_eq!(root_sum, liability, "root sum != liability");

    // Derive the reserve total `R` IN-CIRCUIT by summing the per-account reserve
    // balances. This is the key tightening over an earlier design that took `R` as
    // a single host-supplied number: the host can now only feed the per-account
    // components, and the circuit itself computes the total — so a proof can never
    // commit a reserve total that is not the sum of its declared parts.
    //
    // What is still NOT proven: the per-account balances are HOST-ATTESTED (the
    // zkVM cannot read Stellar), so the circuit does not verify them against
    // on-chain state. The bound `reserve_sequence` is committed to the journal, so
    // `R` stays publicly auditable by re-reading the same accounts at that sequence
    // and re-summing. Binding each balance to ledger state is the next tier.
    assert!(
        !input.reserve_balances.is_empty(),
        "reserve balances must not be empty"
    );
    let mut reserve_total: u64 = 0;
    for bal in &input.reserve_balances {
        reserve_total = reserve_total
            .checked_add(*bal)
            .expect("reserve total sum overflow");
    }

    // Coverage: reserves cover liabilities. An insolvent ledger fails to prove.
    assert!(
        reserve_total >= liability,
        "reserves do not cover liabilities"
    );

    let out = PublicOutputs {
        root,
        solvent: true,
        timestamp: input.timestamp,
        reserve_sequence: input.reserve_sequence,
    };
    // Commit the canonical 45-byte journal the contract can sha256 + parse.
    env::commit_slice(&out.to_bytes());
}
