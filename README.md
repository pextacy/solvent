# Solvent

Zero-knowledge proof of solvency on Stellar. A custodian proves on-chain that
reserves cover customer liabilities without revealing individual balances. Proofs
are generated off-chain in a RISC Zero zkVM program and verified by a Soroban
contract, which writes a solvency attestation to the ledger. Customers can verify
inclusion of their own balance.

See [`docs/`](docs/) for the PRD, technical docs, execution plan, and the
phase breakdown (`docs/phases.md`).

## Layout

- `crypto/`   — Shared, pinned Poseidon2-over-BN254 parameters and the
  build-blocking test vector. Single source of truth for both the guest and the
  contract. (Phase 0)
- `guest/`    — RISC Zero guest program: Poseidon2 Merkle-sum tree, non-negative
  leaf constraint, coverage proof, public outputs. (Phase 2)
- `host/`     — Off-chain driver: reads the ledger, fetches live reserve
  balances, runs the prover, submits the receipt. (Phases 3–4)
- `contract/` — Soroban verifier contract: pins the verifier + guest image id,
  verifies the receipt, stores the attestation, answers read + inclusion queries,
  emits events, and carries admin / pause / upgrade controls. (Phases 1, 3, 5)
- `ledger/`   — Customer ledger generator and the reserve account list. The
  customer ledger is **generated**, not drawn from real customers.
- `web/`      — Next.js (App Router) / React app: attestation view + inclusion
  check, with route handlers that read the contract and serve inclusion paths.
  Backed by **Neon** (Postgres) for the attestation index, the generated ledger,
  and the Merkle nodes used to serve inclusion paths. (Phase 5)

## Honesty

The customer ledger is generated; the generation method is documented in
`ledger/`. The reserve side, the contract, the proofs, and the inclusion checks
are real.

## Phase status

- **Phase 0 (environment & foundations) — done.** All crates scaffolded;
  `solvent-contract` deployed and invocable on Stellar testnet.
- **Phase 1 (on-chain verification path) — done.** A known-good RISC Zero
  Groth16 receipt verifies on testnet, both directly and via
  `solvent-contract.verify_receipt` (cross-contract call to the verifier); a
  tampered receipt is rejected. Reproduce with `scripts/phase1/verify_receipt.sh`.
  Testnet addresses are in `scripts/deployments.env`.
- **Phase 2 (solvency guest) — built & executor-validated.** Poseidon2
  Merkle-sum tree, non-negative leaf constraint, coverage proof, 45-byte journal.
  Negative leaf blocks proving. Heavy real-STARK runs are deferred to the final
  test pass.
- **Phase 3 (verifier contract & storage) — built & deployed.** `submit` binds
  the public outputs to the receipt and stores the attestation; `latest` /
  `attestation` / `count` read it back. The contract **pins** the RISC Zero
  verifier and the guest image id at construction, so a submitter cannot swap in
  a permissive verifier or a foreign program — the proof stays on the critical
  path. It also carries administration (verifier / image-id rotation, admin
  transfer, pause, Wasm upgrade), publishes a `submit` event per attestation, and
  exposes `config()` for operators. Surface and behavior are covered by 18 unit
  tests; the contract builds for `wasm32v1-none`.
- **Phase 4 (reserve binding) — done on testnet.** Reserve total `R` is read live
  from real testnet accounts at a fixed ledger sequence and bound into the proof,
  never asserted. Reproduce the live read + binding (no heavy proof) with
  `scripts/phase4/run_phase4.sh`.
- **Phase 5 (inclusion check & frontend) — code complete.** The contract's
  `check_inclusion(id, balance, path)` recomputes the Poseidon2 path (shared
  `solvent_crypto`) against the latest attestation's root. `solvent export`
  emits the generated ledger and Merkle nodes for Neon. The Next.js app in
  `web/` serves the attestation view and the inclusion check. Reproduce the
  inclusion claim (included → true, excluded → false) plus the SQL export with
  `scripts/phase5/run_phase5.sh`. The end-to-end on-chain run and the measured
  10k-account timing are deferred to the final test pass (consistent with the
  deferred heavy-proof runs).
- **Phase 6 (hardening & final pass) — hardening reproducible; heavy run gated.**
  The M5 security properties are re-checkable on any machine with no proving via
  `scripts/phase6/run_phase6.sh`: a negative-balance leaf **blocks** proof
  generation (the guest's non-negative constraint, checked in the executor), an
  excluded / wrong-balance leaf returns **false** from `check_inclusion` while a
  committed leaf returns **true**, and the guest and contract share one Poseidon2.
  The final end-to-end run — a real STARK + Groth16 proof over the live reserves,
  submitted on-chain — is the deferred heavy step; it is CPU-heavy (~hours on an
  M3, no local GPU) and is **gated behind `RUN_E2E=1`** in that script. To run the
  proof off the local machine, point risc0's prover at a remote backend
  (`RISC0_PROVER=bonsai` + `BONSAI_API_*`) — no code change.

See `docs/phases.md` for the full phase plan, exit criteria, and measured Phase 1
results.
