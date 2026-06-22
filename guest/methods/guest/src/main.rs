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

    let pos = Poseidon2::new();

    let mut leaves = Vec::with_capacity(input.ledger.len());
    let mut liability: u64 = 0;
    for e in &input.ledger {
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

    // Coverage: reserves cover liabilities. An insolvent ledger fails to prove.
    assert!(
        input.reserve_total >= liability,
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
