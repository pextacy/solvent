# Plan — Solvent

Execution plan for the Stellar Hacks: Real-World ZK submission. Window is 14
days. Network is Stellar testnet throughout.

## Objective

Ship a working zero-knowledge proof of solvency: an off-chain RISC Zero prover, a
Soroban verifier contract, and a minimal interface for the public attestation
and per-customer inclusion check. Reserve balances are bound to real testnet
accounts. The proof is the load-bearing component.

## Stack

- Prover: RISC Zero zkVM, guest program in Rust.
- On-chain verification: Soroban contract, verifying the receipt through the
  RISC Zero Stellar verifier.
- Commitment hash: Poseidon2 over the BN254 scalar field, matched exactly
  between the guest program and the contract's native Poseidon2 host function.
- Curve operations: BN254 native host functions.
- Reserve read: Stellar RPC / Horizon for live testnet balances.
- Backend: Rust (Axum) service — the single integration point between the web app
  and the chain. A multi-tenant REST API plus workers (attestation indexer, proof-
  run orchestrator, reserve monitor, scheduler) that call the contract via RPC and
  assemble inclusion paths.
- Frontend: Next.js (App Router) + React. A thin frontend over the backend API:
  a public dashboard and an operator/admin console; its route handlers proxy the
  backend rather than touching the chain or database directly.
- Database: Neon serverless Postgres — owned by the backend. Indexes on-chain
  attestation history and stores the generated ledger and Merkle nodes for
  inclusion-path serving. Holds only generated data and derivations of real
  artifacts.

RISC Zero is chosen over Circom for the first version because solvency is an
aggregation over many accounts, which is natural to express as Rust in the zkVM
and avoids circuit blow-up. A Circom + Groth16 variant is a post-submission
follow-up, not part of this plan.

## Milestones

### M1 — Pipeline proven end to end (Day 2)
Deploy the RISC Zero Stellar verifier to testnet and verify a sample receipt
through a Soroban call. This retires the highest-risk integration first.
Done when: a known-good receipt verifies on testnet from a script.

### M2 — Solvency guest program (Day 5)
Guest builds the Poseidon2 Merkle-sum tree, enforces non-negative leaves,
computes `L`, accepts authenticated reserve totals as `R`, proves `R >= L`, and
commits root, result, and timestamp as public outputs.
Done when: proving succeeds on a 100-account ledger and fails when a
negative-balance leaf is injected.

### M3 — Verifier contract and reserve binding (Day 8)
Contract verifies the receipt, stores the attestation, and binds `R` to real
testnet reserve account balances read at proving time.
Done when: a proof over real reserve accounts writes a correct attestation that
the read function returns.

### M4 — Inclusion check (Day 11)
Contract inclusion function recomputes a customer path with the native Poseidon2
host function and confirms it against the stored root. The Next.js / React app
exposes the attestation view and the inclusion check, both against live contract
responses; an indexer mirrors attestations into Neon and a route handler
assembles inclusion paths from the Merkle nodes stored there. Scaled to a
10,000-account ledger with measured timing recorded in the README.
Done when: inclusion returns true for an included leaf and false for an excluded
one, on-chain, through the interface.

### M5 — Recording and documentation (Day 13)
Two-to-three minute walkthrough and final README. README states which inputs are
real and how the customer ledger is generated.
Done when: recording shows the full flow and the repo is clean.

### M6 — Buffer and submit (Day 14)
Reserved for slippage. Submit before the deadline rather than on it.

## Day-by-day

- Day 1: Environment setup. Work through the RISC Zero and Soroban tutorials.
  Deploy the verifier skeleton to testnet.
- Day 2: Verify a sample receipt on testnet from a script. Close M1.
- Day 3: Guest program scaffold. Poseidon2 implementation matched to the host
  function parameters. Tree builder over a small ledger.
- Day 4: Non-negative leaf constraint, liability sum, `R >= L` check.
- Day 5: Public output commitment. Negative-leaf failure test. Close M2.
- Day 6: Contract receipt verification wired to the guest's public outputs.
- Day 7: Attestation storage and read function.
- Day 8: Reserve binding to live testnet account balances. Close M3.
- Day 9: Inclusion function using native Poseidon2.
- Day 10: Next.js app: attestation view with real loading, empty, and error
  states. Stand up Neon and the attestation indexer.
- Day 11: Next.js app: inclusion check against live contract, paths assembled
  from Merkle nodes in Neon. Scale to 10,000 accounts and record timing. Close
  M4.
- Day 12: Hardening pass. Re-run negative-leaf and excluded-leaf cases.
- Day 13: Record the walkthrough. Finalize README. Close M5.
- Day 14: Buffer. Submit. Close M6.

## Risk register

- **Hash parameter mismatch between guest and host.** The guest's Poseidon2 and
  the contract's native Poseidon2 must use identical field, round constants, and
  matrix, or roots will not agree. Mitigation: lock parameters from the Stellar
  SDK on Day 3 and assert equality with a shared test vector before building the
  tree.
- **Verifier integration slips.** Mitigation: M1 is first, not last.
- **Proving time at scale.** Mitigation: develop on small ledgers, scale only at
  M4, and record real timing rather than claiming an untested figure.
- **Reserve read instability.** Mitigation: bind reserve balances at a fixed
  ledger sequence and record that sequence in the attestation inputs.

## Definition of done

- A proof over a customer ledger verifies on testnet and writes an attestation.
- The reserve figure is bound to real testnet balances.
- Inclusion returns the correct on-chain result for included and excluded
  leaves.
- A negative-balance leaf blocks proof generation.
- The walkthrough shows the full flow and the README is honest about real versus
  generated inputs.
