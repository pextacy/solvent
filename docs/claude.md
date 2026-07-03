# CLAUDE.md

Guidance for working in this repository.

## Project

Solvent is a zero-knowledge proof of solvency on Stellar. A custodian
proves on-chain that reserves cover customer liabilities without revealing
individual balances. Proofs are generated off-chain in a RISC Zero zkVM program
and verified by a Soroban contract, which writes a solvency attestation to the
ledger. Customers can verify inclusion of their own balance.

The zero-knowledge proof is the core of the system. Any change that reduces the
proof to decoration is wrong.

## Repository layout

- `guest/` — RISC Zero guest program. Builds the Poseidon2 Merkle-sum tree,
  enforces non-negative leaves, computes liability and reserve totals, proves
  reserve covers liability, and commits public outputs.
- `host/` — Off-chain driver. Reads the customer ledger and reserve account
  list, fetches live reserve balances from Stellar, runs the prover, and submits
  the receipt to the contract.
- `contract/` — Soroban verifier contract. Verifies the receipt, stores the
  attestation, and exposes the read and inclusion-check functions.
- `backend/` — Rust (Axum) service: the single integration point between the web
  app and the chain. A multi-tenant REST API plus background workers (attestation
  indexer, RISC Zero proof-run orchestrator, reserve monitor, cron scheduler). It
  owns Neon, runs the contract reads, assembles inclusion paths, and performs the
  live reserve reads.
- `web/` — Next.js (App Router) / React app. A thin frontend over the backend
  API: a public dashboard (attestation view + inclusion check) and an
  operator/admin console. It holds no database or contract access of its own.
- `crypto/` — Pinned Poseidon2-over-BN254 parameters and the build-blocking test
  vector. Single source of truth shared by the guest and the contract.
- `ledger/` — Customer ledger generator and the reserve account list.

The backend is backed by **Neon** (serverless Postgres): it indexes on-chain
attestation history and stores the generated ledger and Merkle nodes used to
serve inclusion paths. Neon holds only generated data and derivations of real
artifacts; the contract is the source of truth.

## Tech and versions

- Rust for the guest, host, and contract.
- RISC Zero zkVM for proving, verified on-chain through the RISC Zero Stellar
  verifier.
- Soroban SDK for the contract, compiled to Wasm.
- Stellar testnet is the reference network: the live deployment, every
  `scripts/phase*/` flow, and all documented addresses are testnet. `scripts/mainnet/`
  provides the equivalent deploy/attest tooling for an opt-in Public-network
  deployment (separate, gitignored credentials in `deployments.mainnet.env`); it
  changes no defaults and is not part of the demo path.
- Poseidon2 over the BN254 scalar field for the commitment hash.
- Next.js (App Router) + React for the web app.
- Neon (serverless Postgres) for the attestation index, the generated ledger, and
  the Merkle nodes used to serve inclusion paths.

## Hard rules

### Cryptography
- The guest's Poseidon2 and the contract's Poseidon2 must use identical
  parameters: field, round constants, and matrix. Soroban has no native Poseidon2
  host function, so the contract computes Poseidon2 in Wasm via the shared
  `solvent_crypto` crate — the same code the guest uses, so they are identical by
  construction. The shared `solvent_crypto::test_vector()` is the build-blocking
  guard; a mismatch is a build-blocking failure.
- Leaf balances must be range-checked as non-negative inside the guest. This is
  the defense against liability under-reporting and must never be removed or
  weakened.
- The reserve total must be bound to live Stellar account balances read at a
  fixed ledger sequence. Never accept an asserted reserve figure.

### Interface
- Solid colors only. Do not use gradients anywhere.
- Do not ship mock data, placeholder text, or TODO markers in any rendered
  surface. Every displayed value must come from a real contract call, a real
  network read, or a real proof output.
- Loading, empty, and error states are real states driven by real responses.
  Do not fake them and do not paper over them with filler.
- Do not invent fields the contract does not return. The view shows what the
  contract actually stores: status, timestamp, root, prover account.

### Honesty
- The customer ledger is generated, not drawn from real customers. The README
  must say so and describe the generation method. Do not present generated data
  as if it were real customer data.
- The reserve side, the contract, the proofs, and the inclusion checks are real.
  Keep that distinction accurate everywhere.
- Neon stores only generated data (the ledger) and derivations of real artifacts
  (the on-chain attestation mirror, the Merkle nodes). Never let the database
  become a source of fabricated values; the contract is the source of truth for
  the attestation and the inclusion result.

## Commands

- Build the guest and host: `cargo build --release` in `host/`.
- Run the prover over a ledger: `cargo run --release -- prove` in `host/` with
  the ledger and reserve list as inputs.
- Build the contract: `cargo build --target wasm32v1-none --release` in
  `contract/`. (Soroban SDK 26 on Rust 1.84+ rejects `wasm32-unknown-unknown`,
  which enables reference-types/multi-value; use `wasm32v1-none`.)
- Deploy and invoke the contract: use the Stellar CLI against testnet.
- Run the interface: standard dev server in `web/`.

Confirm exact flags against each crate's manifest before relying on them; do not
assume flags that are not present in the project.

## Working style

- Verify the on-chain verification path first, before building application logic.
  The receipt-to-contract integration is the highest risk in the project.
- Develop the guest on a small ledger. Scale to the full ledger only once the
  contract path is working, and record real timing.
- Keep public outputs minimal: root, solvency result, timestamp. Keep liability
  and reserve totals private unless a configuration flag exposes them.
- When a change touches the hash, the leaf constraint, or the reserve binding,
  re-run the negative-leaf and excluded-leaf checks before moving on.

## What not to do

- Do not move the proof off the critical path.
- Do not relax the non-negative leaf constraint to make a demo pass.
- Do not substitute a static reserve figure for a live balance read.
- Do not add gradients, mock data, placeholders, or TODO markers to the
  interface.
- Do not claim a performance number that has not been measured on the actual
  ledger size.
