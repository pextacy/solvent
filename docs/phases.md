# Phases — Solvent

A phase-by-phase execution breakdown for **Solvent**, a zero-knowledge proof of
solvency on Stellar. This document decomposes the project into self-contained
phases. Each phase lists scope, the work per component (guest / host / contract /
frontend / ledger), inputs, outputs, exit criteria, and risks.

The ordering is deliberate: the highest-risk integration (receipt verification
on-chain) is retired first, the zero-knowledge core is built second, and the
application surfaces come last. **The proof is the load-bearing component — no
phase is allowed to reduce it to decoration.**

---

## Component map

| Component | Path | Language / Runtime | Responsibility |
|-----------|------|--------------------|----------------|
| Guest program | `guest/` | Rust on RISC Zero zkVM | Builds the Poseidon2 Merkle-sum tree, enforces constraints, proves `R >= L`, commits public outputs |
| Host driver | `host/` | Rust (native) | Assembles inputs, reads live reserve balances, runs the prover, submits the receipt |
| Verifier contract | `contract/` | Rust → Wasm (Soroban SDK) | Verifies the receipt, stores the attestation, answers read + inclusion queries |
| Backend service | `backend/` | Rust (Axum) | Multi-tenant REST API + workers (indexer, proof-run orchestrator, reserve monitor, scheduler). Owns Neon, runs contract reads and inclusion-path assembly. The single integration point between `web/` and the chain |
| Web app | `web/` | Next.js (React) | Thin frontend over the backend API: public dashboard (attestation view + reserves + inclusion check) and operator/admin console. Holds no DB or contract credentials |
| Database | Neon (Postgres) | Serverless Postgres | Owned by `backend/`. Indexes on-chain attestation history; stores the generated ledger and Merkle nodes used to serve inclusion paths |
| Ledger tooling | `ledger/` | Rust / script | Generates the customer ledger, holds the reserve account list |

**Data source:** Stellar testnet — holds the real reserve accounts and the
written attestation. Neon mirrors/derives only real artifacts (on-chain
attestations, the committed ledger); it is never a source of fabricated values.

### Frontend & data stack

- **Frontend:** React via **Next.js** (App Router). UI surfaces plus server-side
  route handlers that call Stellar RPC / the contract and read/write Neon.
- **Database:** **Neon** serverless Postgres. Three roles:
  1. **Attestation history** — an indexer mirrors each on-chain attestation
     (result, timestamp, root, prover, reserve sequence) so the UI can browse
     history. The values are real on-chain data.
  2. **Committed ledger + Merkle nodes** — stores the generated customer ledger
     and the Poseidon2 Merkle-sum tree nodes so a route handler can assemble a
     customer's inclusion path on request.
  3. **Reserve read cache** — optional cache of reserve balances at the recorded
     ledger sequence, for reproducible re-reads.

  Neon holds only derivations of real artifacts; the contract remains the source
  of truth for the attestation and the inclusion result.

---

## Phase 0 — Environment & foundations

**Goal.** A reproducible build and deploy environment for all four crates, with
the cryptographic parameters pinned before any tree is built.

### Backend / tooling
- Install and pin the RISC Zero zkVM toolchain, the Rust toolchain, the Soroban
  SDK, and the Stellar CLI.
- Stand up testnet access: an account funded via friendbot, RPC / Horizon
  endpoints, and the Stellar CLI configured against testnet.
- Lock Poseidon2 parameters (field = BN254 scalar field, round constants,
  matrix) from the Stellar SDK documentation for the deployed protocol version.
  Record them in a single shared source of truth consumed by both guest and
  contract.

### Smart contract
- Deploy a minimal verifier skeleton contract to testnet to confirm the build →
  deploy → invoke loop works end to end.

### Exit criteria
- All crates build locally.
- A skeleton contract deploys and is invocable on testnet.
- Poseidon2 parameters are pinned in one place and referenced by both sides.

### Risks
- **Hash parameter ambiguity.** Mitigation: source parameters from the SDK for
  the exact protocol version, never hand-roll them.

---

## Phase 1 — On-chain verification path (highest risk first)

**Goal.** Prove the receipt-to-contract integration before building any
application logic. This is the single highest-risk dependency in the project.

### Smart contract
- Deploy the **RISC Zero Stellar verifier** to testnet.
- Wire a Soroban call that hands a RISC Zero receipt to the verifier and checks
  the verification result.

### Backend
- A script that takes a known-good sample receipt and submits it for on-chain
  verification through the contract.

### Inputs
- A known-good sample RISC Zero receipt.

### Outputs
- On-chain confirmation that the receipt verified.

### Exit criteria
- A known-good receipt verifies on testnet, driven from a script. (Milestone M1.)

### Risks
- **Verifier integration slips.** Mitigation: this phase is first, not last —
  everything downstream depends on it.

### Status — DONE (2026-06-21, Stellar testnet)
Highest-risk integration retired. Measured on testnet:

- Deployed the Nethermind RISC Zero **Groth16 verifier** (selector `73c457ba`,
  version 3.0.0) — the blog's router `CBY3…` was gone after a testnet reset, so we
  built and deployed it ourselves from
  `github.com/NethermindEth/stellar-risc0-verifier`:
  `CDUKKEFHXSERU4BKO73EIG4FA7OUVD3NGD7K2XEQZ2775NH2BQF3CEEE`.
- Deployed `solvent-contract` with a `verify_receipt` function that
  **cross-contract-calls** the verifier (the receipt→contract path Phase 3's
  `submit` builds on): `CBVEVHA6QLAKMRAXWBLWZAXC63375OAO5UHHXZKQS7S3UHC3FSZJCL7J`.
- **Known-good receipt** (the verifier's own test vector: 260-byte seal prefixed
  with `73c457ba`, image id `a77e…95b9`, journal `0x01000078` →
  `journal_digest = sha256` `0975…0608`): `verify` returns `Ok` both directly and
  via `verify_receipt`.
- **Negative test:** a tampered journal is rejected with `Error(Contract, #0)` =
  `InvalidProof`; the cross-call traps. Verification discriminates.
- Reproducible: `scripts/phase1/verify_receipt.sh`; addresses in
  `scripts/deployments.env`.

> Note: the receipt here is a known-good **sample**. Generating Solvent's own
> Groth16 receipt from the guest is Phase 2 (STARK proving) + the STARK→Groth16
> wrap; this phase only proves the on-chain verification path.

---

## Phase 2 — Solvency guest program (the zero-knowledge core)

**Goal.** A guest program that builds the commitment, enforces every constraint,
proves coverage, and commits the public outputs. This is the cryptographic heart
of Solvent.

### Guest program (`guest/`)
1. **Poseidon2 implementation** matched exactly to the contract's native host
   function parameters. Before constructing any tree, assert the guest's
   Poseidon2 and the contract's Poseidon2 produce the **same digest for a shared
   test vector**. A mismatch is a build-blocking failure.
2. **Merkle-sum tree builder.** Each leaf holds a customer identifier and a
   balance. Each internal node holds the Poseidon2 hash of its children together
   with the sum of their subtree balances. The root holds the total liability `L`
   and the binding digest.
3. **Non-negative leaf constraint.** Every leaf balance is range-checked to be
   non-negative. This is the defense against liability under-reporting and must
   never be removed or weakened.
4. **Consistent sums.** Each internal node's sum equals the sum of its children,
   up to the root, so `L` is the true sum of committed balances.
5. **Coverage proof.** Accepts a host-supplied reserve total `R` and proves
   `R >= L`. The proof binds `R` into the statement but does not prove that `R`
   equals real on-chain reserves — the zkVM cannot read Stellar, so `R` is
   host-attested and audited by re-reading at the committed sequence (see
   Phase 4).
6. **Public output commitment.** Emits: commitment root, solvency result,
   attestation timestamp, and the reserve ledger sequence. `L` and `R` are
   **private by default**, exposable individually only by configuration.

### Ledger tooling (`ledger/`)
- A small generated ledger (≈100 accounts) for development.

### Inputs
- Customer ledger (identifier, balance) rows.
- Host-supplied reserve total `R` and the reserve ledger sequence.

### Outputs
- A receipt plus public outputs (root, result, timestamp, reserve sequence).

### Exit criteria
- Proving succeeds on a 100-account ledger.
- Proving **fails** when a negative-balance leaf is injected, demonstrating the
  under-reporting defense. (Milestone M2.)

### Risks
- **Hash parameter mismatch** silently breaks roots/paths. Mitigation: the shared
  test-vector assertion runs before any tree is built.
- **Proving time at scale.** Mitigation: develop small here; scale only in
  Phase 5.

### Status — built & validated (2026-06-22)
The zero-knowledge core is implemented and validated by execution; the heavy
real-STARK runs are deferred to the final test pass.

- **Poseidon2 ported to no_std** (`crypto/`): a faithful port of the `zkhash`
  BN254 reference (t=3, d=5, R_F=8, R_P=56), round constants extracted at build
  time. A `#[cfg(test)]` cross-check asserts it reproduces `zkhash` **byte-for-
  byte** — so the guest and the host share one Poseidon2.
- **Guest** (`guest/methods/guest/`): reads the ledger + authenticated `R` +
  sequence, asserts every leaf non-negative, builds the Poseidon2 Merkle-sum
  tree, computes `L`, asserts `R >= L`, and commits a canonical 45-byte journal
  (root ‖ solvent ‖ timestamp ‖ reserve_sequence). Compiles to riscv32im
  (331 KB ELF).
- **Executor (measured):** 8 accounts = 14.6M cycles; **100 accounts = 210M
  cycles**, executes cleanly. The host recomputes the root independently and it
  **matches the guest's committed root** (`L` stays private).
- **Negative-leaf defense (measured):** injecting a negative balance makes the
  guest panic (`negative leaf balance`), so no proof can be produced. ✔
- **Prover wired:** `solvent prove` builds a real STARK receipt and verifies it
  against the image id. Real proving is CPU-heavy on the dev machine (Apple M3,
  no GPU path enabled): ~14.6M cycles/proof for 8 accounts, so a 100-account
  proof (~210M cycles) is ~hours on CPU.

**Deferred to the final test pass:** generating + verifying the real 100-account
STARK receipt (and, for the on-chain path, the STARK→Groth16 wrap). Reproduce the
execution + negative checks now with `scripts/phase2/run_phase2.sh`; the full
proof is gated behind `PROVE_COUNT`.

---

## Phase 3 — Verifier contract & attestation storage

**Goal.** The contract verifies the guest's real receipt and persists an
attestation that a read function returns.

### Smart contract (`contract/`)
- **`submit(receipt, public_outputs, prover) -> attestation_id`.** Verifies the
  RISC Zero receipt through the RISC Zero Stellar verifier, checks that the
  public outputs are bound to the receipt, stores an attestation record, and
  returns its identifier. Rejects invalid receipts.
- **`latest() -> attestation`.** Returns the most recent stored attestation.
- **Stored attestation record:**
  - `result` — solvency outcome
  - `timestamp` — when the attestation was written
  - `root` — liability commitment root
  - `prover` — account that submitted the proof
  - `reserve_sequence` — ledger sequence at which reserves were read

  Do not invent fields the contract does not return.

### Backend (`host/`)
- Wire the host so that after proving it calls `submit` with the receipt and
  public outputs, then confirms the attestation via `latest()`.

### Exit criteria
- A proof generated by the Phase 2 guest verifies in the contract and writes a
  correct attestation that `latest()` returns. (Partial Milestone M3.)

### Risks
- **Public-output binding.** The contract must confirm the public outputs are
  bound to the receipt, not merely well-formed. Reject anything unbound.

### Status — built & deployed; hardened 2026-06-22
- **Contract** (`contract/`): `submit(seal, public_outputs, prover) -> u32`,
  `latest()`, `attestation(id)`, `count()`. `submit` binds the outputs to the
  receipt by computing `journal_digest = sha256(public_outputs)` **inside the
  contract** and handing it to the verifier cross-call, so tampered or unbound
  outputs can't be stored; it then parses the canonical 45-byte journal into the
  attestation.
- **Verifier + image id are pinned at construction**, not caller-supplied.
  `__constructor(admin, verifier, image_id)` stores them; `submit` reads them
  from storage. This closes a soundness hole: previously a submitter could pass a
  permissive verifier address and an arbitrary image id and forge an attestation,
  reducing the proof to decoration. Now only a real receipt from the registered
  guest, verified by the registered verifier, can be stored.
- **Administration & lifecycle:** `set_verifier` / `set_image_id` (rotation —
  the testnet verifier can be wiped by a reset, and the image id changes when the
  guest changes), `set_admin` (two-sided transfer), `pause` / `unpause`,
  `upgrade(wasm_hash)`. All gated on admin auth.
- **Events & views:** a `("submit", id)` event per attestation (so the indexer
  subscribes rather than polls) plus `("config", …)` events on rotation; `admin`
  / `verifier` / `image_id` / `paused` / `config` read views.
- **Build & tests:** the contract enables `soroban-sdk/alloc` (the shared
  `solvent-crypto` → ark-bn254 allocates) and builds for `wasm32v1-none`; 18 unit
  tests cover binding, pinning, rotation, pause/auth, events, and inclusion. The
  deployed `APP_ID` in `scripts/deployments.env` predates the pinning change —
  redeploy via `DEPLOY=1 scripts/phase3/run_phase3.sh`, which passes the
  constructor args.
- **Host** (`host/`): `solvent submit` proves to Groth16, derives the on-chain
  artifacts (`seal = selector ‖ groth16.seal`, image id, public outputs), calls
  `submit`, and confirms `latest()`'s root matches the submitted proof.
- **Deferred to the final test pass:** the end-to-end RUN, which needs a real
  Groth16-wrapped receipt (STARK proof + STARK→Groth16 wrap, the heavy step).

---

## Phase 4 — Reserve binding to live Stellar balances

**Goal.** The reserve figure `R` is a **host-attested** input drawn from real
testnet account balances read at a fixed ledger sequence, made publicly auditable
by committing that sequence — not a cryptographically verified number. (The zkVM
cannot read Stellar, so `R` cannot be proven in-circuit here; see "Scope and
honest framing" below.)

### Backend (`host/`)
- Read live balances of the fixed reserve account set from Stellar RPC / Horizon
  at a fixed ledger sequence.
- Pass these balances and the sequence into the guest. The guest treats `R` as a
  given input and proves `R >= L`; it does not (and cannot) verify that `R`
  matches on-chain reserves.
- Carry the reserve ledger sequence through to the attestation so the read is
  reproducible by a third party.

### Ledger tooling (`ledger/`)
- Maintain the reserve account list: real Stellar testnet account identifiers
  whose balances form the reserve total.

### Guest program
- Computes `R` from the passed-in reserve balances (already supported from
  Phase 2), now fed from live host reads rather than fixtures. The guest takes
  these balances as trusted inputs; it has no way to check them against Stellar.

### Inputs
- Reserve account list, live reserve balances, fixed ledger sequence.

### Outputs
- An attestation whose reserve side anyone can re-read at the recorded sequence.

### Exit criteria
- A proof over **real** reserve accounts writes a correct attestation, with the
  reserve figure bound to live testnet balances at a recorded sequence.
  (Milestone M3 complete.)

### Scope and honest framing
The proof does **not** establish that `R` equals the real on-chain reserves. The
zkVM cannot read Stellar, so `R` is a value the host feeds the guest; the ZK
statement only shows `R >= L` for that committed `R`. Trust in `R` therefore
rests on the host/prover plus a reproducible audit — re-reading the same reserve
accounts at the committed sequence — not on the proof itself. Proving `R` against
authenticated on-chain state *inside* the circuit (full in-circuit reserve
binding) is a known limitation and documented future work (see Phase 6 follow-ups
and `docs/docs.md` §10). Separately, the proof does not establish customer-set
completeness (no omitted or duplicated accounts); that is asserted by whoever
builds the ledger.

### Risks
- **Reserve read instability.** Mitigation: bind balances at a fixed ledger
  sequence and record that sequence with the attestation.
- **Mis-attested reserves.** `R` is host-attested, not proven in-circuit, so a
  dishonest host could commit an `R` that does not match the chain. Mitigation
  (not prevention): the committed sequence makes the figure reproducibly
  auditable, so a mismatch is publicly detectable. Full prevention needs
  in-circuit reserve binding (future work).

### Status — done on testnet (2026-06-22)
The reserve read is real and bound to live balances at a recorded sequence; the
figure `R` is host-attested and publicly re-checkable, not proven in-circuit.

- **Reserve accounts:** 3 real Stellar testnet accounts created + friendbot-
  funded, listed in `ledger/reserves.txt`
  (`GDZW…`, `GDXA…`, `GA2M…`).
- **Live read (measured):** `solvent reserves` reads each account's native
  balance from Horizon and sums them — R = 300,000,000,000 stroops (30,000 XLM)
  at ledger sequence ~3,213,085. Parsed as integer stroops (no floating point).
  The bound ledger sequence is read *after* the balances (so it is an upper bound
  on every read), and each account's `last_modified_ledger` is captured so an
  auditor can confirm R is reproducible at that sequence — the read is rejected if
  a reserve account was modified after the recorded sequence.
- **Bound into the proof:** `solvent exec --ledger … --reserves
  ledger/reserves.txt` feeds the live `R` and the ledger sequence into the guest
  as inputs; the guest commits `reserve_sequence` in the journal, so the
  attestation carries it and anyone can re-read the same accounts at that
  sequence. The host root matches the guest's committed root; `R >= L` holds with
  the live `R`. Note this binds `R` *into* the statement and makes it auditable —
  it does not prove `R` matches on-chain reserves (the guest cannot read
  Stellar); that re-read is the auditor's job, per "Scope and honest framing".
- **Reproduce** the live read + binding (no heavy proof) with
  `scripts/phase4/run_phase4.sh`.
- **Deferred to the final test pass:** producing the real Groth16 receipt over
  these live reserves and writing the attestation on-chain (the heavy proof step).
  The binding logic is complete and executor-validated.

---

## Phase 5 — Inclusion check & frontend

**Goal.** Customers can confirm their own balance is in the proven set, on-chain,
through a real interface. Both application surfaces ship here.

### Smart contract (`contract/`)
- **`check_inclusion(leaf, path) -> bool`.** Recomputes the Merkle path from the
  given leaf using the **native Poseidon2 host function** and returns whether it
  resolves to the root of the latest attestation. True for an included leaf,
  false otherwise.
- **`check_inclusion_at(att_id, leaf, path) -> bool`.** The same, against a
  chosen historical attestation's root (false when that attestation does not
  exist) — so inclusion can be checked against any past attestation, not only the
  latest.

### Frontend — Next.js / React (`web/`)
A Next.js (App Router) app, two surfaces, both driven by real responses:

1. **Attestation view.** Shows the latest attestation's status, timestamp, root,
   prover account, and reserve ledger sequence. Loading, empty (no attestation
   yet), and error states are **real states** reflecting real contract and
   network responses — never faked or papered over. Reads either directly from
   the contract via RPC or from the Neon attestation-history index (which mirrors
   real on-chain data).
2. **Inclusion check.** A customer enters their identifier and balance; a Next.js
   route handler assembles their Merkle path from the committed ledger stored in
   Neon; the contract's `check_inclusion` returns the result, displayed exactly
   as returned.

**Interface hard rules:**
- Solid colors only — no gradients anywhere.
- No mock data, placeholder text, or TODO markers in any rendered surface.
- Every displayed value comes from a real contract call, network read, or proof
  output.
- Do not invent fields the contract does not return.

### Backend — Next.js route handlers + Neon
- **Inclusion-path service.** Given a customer leaf, return the leaf contents
  plus the sibling hashes and subtree sums along the path to the root —
  sufficient for the contract to recompute the root. Paths are assembled from the
  Merkle nodes stored in Neon.
- **Attestation indexer.** Mirror each on-chain attestation into Neon so the view
  can read history quickly. The mirror reflects real chain state only.
- **Schema (Neon Postgres).** `attestations` (result, timestamp, root, prover,
  reserve_sequence), `ledger_entries` (customer_id, balance — generated),
  `merkle_nodes` (level, index, hash, subtree_sum).

### Scale
- Scale the ledger to **10,000 accounts** and record **measured** timing in the
  README (no claimed-but-untested figures).

### Exit criteria
- Inclusion returns **true** for an included leaf and **false** for an excluded
  one, on-chain, through the interface. (Milestone M4.)
- Both surfaces render real loading / empty / error states.

### Risks
- **Hash mismatch between guest tree and contract inclusion path.** Same guard as
  Phase 2 — identical Poseidon2 parameters, validated by the shared test vector.

### Status — code complete (2026-06-22)
Both application surfaces and the on-chain inclusion check are implemented. The
heavy on-chain run and measured timing are deferred to the final test pass, in
line with the project-wide decision to defer the real-proof runs.

- **Contract** (`contract/`): `check_inclusion(id, balance, path) -> bool`
  recomputes the Poseidon2 Merkle-sum path from the leaf up to — and compares
  against — the **latest attestation's** root, and returns the verdict (never
  traps: no attestation, an excluded leaf, a wrong balance, or a sum overflow all
  yield `false`). The contract depends on `solvent_crypto`, so its Poseidon2 is
  **byte-for-byte the guest's** — the "identical parameters" hard rule is met by
  construction, not by a re-implementation. Unit tests build a tree with
  `solvent_crypto`, submit its root, and assert every committed leaf returns
  `true` while a wrong balance / excluded leaf returns `false`.
- **Shared crypto** (`crypto/`): added `build_levels`, `inclusion_path`,
  `root_from_path`, and a streaming `InclusionVerifier` (so the contract folds
  path steps without touching the field type or allocating), plus `test_vector()`.
- **Host** (`host/`): `solvent export --ledger <csv>` builds the tree and emits an
  idempotent SQL seed (`ledger_entries` + `merkle_nodes`) for Neon, and prints the
  root the operator must match against the on-chain attestation.
- **Backend + Frontend** (`backend/` + `web/`): the architecture settled on a
  dedicated Rust (Axum) backend service as the single integration point, with the
  Next.js app a thin frontend over it. The backend reads `latest()` from the
  contract, mirrors attestations into Neon, assembles inclusion paths from Neon's
  stored Merkle nodes, and calls `check_inclusion` on-chain; the web app's
  `/api/attestation` and `/api/inclusion` route handlers proxy the backend, and an
  operator/admin console (`/operator`) drives the management endpoints. Real
  loading / empty / error states, solid colors only, no mock data. The Neon schema
  lives in `backend/migrations/`.

**Scale to 10k.** The generator already takes `--count`:
`cargo run --release -- --count 10000 --seed 1 > ledger/data/ledger10k.csv`, then
`solvent export --ledger ledger/data/ledger10k.csv`. A 10k tree is 14 levels, so
`check_inclusion` recomputes ~28 Poseidon2 permutations per call — its on-chain
CPU budget must be measured on the real network in the final pass (no
claimed-but-untested figure is recorded here).

**Deferred to the final test pass:** generating the real 10k Groth16 attestation,
loading Neon, and exercising included/excluded leaves on-chain through the UI
(Milestone M4), plus the measured timing for the README.

---

## Phase 6 — Hardening, recording & submission

**Goal.** Prove the security properties hold under adversarial inputs, document
honestly, and submit.

### All components
- **Re-run the negative-leaf case:** a negative-balance leaf must block proof
  generation.
- **Re-run the excluded-leaf case:** an excluded leaf must return false from
  `check_inclusion`.
- Re-run these checks whenever a change touches the hash, the leaf constraint, or
  the reserve binding.

### Documentation
- Finalize the README. It must state exactly which inputs are **real** (the
  reserve accounts and their live balances, the contract, the proofs, the
  inclusion checks) and which are **generated** (the customer ledger), and
  describe the ledger generation method. Do not present generated data as real
  customer data.
- State the reserve guarantee precisely: `R` is a **host-attested** input,
  publicly auditable by re-reading the reserve accounts at the committed ledger
  sequence, and is **not** proven in-circuit. Do not claim `R` is cryptographically
  verified or "never asserted". Note in-circuit reserve binding and customer-set
  completeness as documented limitations / future work.

### Recording
- A two-to-three minute walkthrough showing the full flow end to end.

### Exit criteria (Definition of done)
- A proof over a customer ledger verifies on testnet and writes an attestation.
- The reserve figure is bound to real testnet balances.
- Inclusion returns the correct on-chain result for included and excluded leaves.
- A negative-balance leaf blocks proof generation.
- The walkthrough shows the full flow; the README is honest about real vs.
  generated inputs and the repo is clean. (Milestones M5, M6.)

### Status — hardening reproducible; heavy run gated (2026-06-23)
The security properties are re-checkable on any machine with no proving; the
final end-to-end run stays deferred (and is now gated so it never runs by
accident on the dev machine).

- **Hardening (M5), reproducible offline** via `scripts/phase6/run_phase6.sh`:
  1. the shared Poseidon2 reproduces the build-blocking test vector (guest ==
     contract hash, by construction);
  2. a **negative-balance leaf blocks proof generation** — the guest asserts
     `balance >= 0` and the executor fails before any STARK work, so no proof can
     be produced (the under-reporting defense);
  3. an **excluded / wrong-balance leaf returns `false`** from `check_inclusion`
     while a committed leaf returns `true` — the contract's real submit +
     check_inclusion path against a mock verifier.
- **Final end-to-end run — still deferred, now gated.** Part B of the script
  (real STARK + Groth16 proof over the live reserves, submitted on-chain) is
  behind `RUN_E2E=1` and OFF by default; CPU proving is ~hours on an M3 and the
  Groth16 wrap needs Docker. The host calls risc0's `default_prover()`, which
  honors `RISC0_PROVER` — set `RISC0_PROVER=bonsai` (+ `BONSAI_API_*`) to prove
  off the local machine with no code change.
- **Deferred to that run:** the on-chain attestation over the live reserves, the
  10k-account measured timing for the README, and the walkthrough recording.
  The contract `APP_ID` in `scripts/deployments.env` predates the Phase 3 pinning
  change — redeploy with `DEPLOY=1 scripts/phase3/run_phase3.sh` as part of the
  final pass.

---

## End-to-end flow (across phases)

```
customer ledger ─┐
                 ├─► host ─► guest (zkVM) ─► receipt + public outputs ─► contract ─► attestation
reserve balances ┘                                                          ▲
   (live from testnet at fixed ledger sequence)                             │
customer + path ───────────────────────────────────────────────────────────┘
                              (inclusion check, native Poseidon2)
```

1. Operator prepares the customer ledger and reserve account list.
2. Host reads live reserve balances at a fixed ledger sequence.
3. Host runs the guest → commitment built, constraints enforced, coverage proven
   → receipt + public outputs.
4. Host submits receipt + public outputs to the contract.
5. Contract verifies the receipt and writes the attestation.
6. Auditor reads the latest attestation.
7. Customer fetches their inclusion path; the contract confirms inclusion against
   the attestation root.

---

## Phase → milestone → timeline mapping

| Phase | Focus | Milestone | Target day (14-day window) |
|-------|-------|-----------|----------------------------|
| 0 | Environment & parameter pinning | — | Day 1 |
| 1 | On-chain verification path | M1 | Day 2 |
| 2 | Solvency guest program | M2 | Days 3–5 |
| 3 | Verifier contract & storage | M3 (part) | Days 6–7 |
| 4 | Reserve binding (live balances) | M3 | Day 8 |
| 5 | Inclusion check & frontend, scale to 10k | M4 | Days 9–11 |
| 6 | Hardening, recording, submit | M5, M6 | Days 12–14 |

---

## Cross-cutting invariants (every phase must respect)

### Cryptography
- Guest Poseidon2 and contract native Poseidon2 use **identical** field, round
  constants, and matrix. Assert equality against a shared test vector before
  building any tree. A mismatch is a build-blocking failure.
- Leaf balances are range-checked non-negative **inside the guest**. Never
  removed or weakened.
- The reserve total `R` is drawn from a **live** Stellar balance read at a fixed
  ledger sequence and that sequence is committed, so `R` is reproducibly
  auditable. `R` is host-attested, not proven in-circuit — do not present it as a
  cryptographically verified figure. Full in-circuit reserve binding is future
  work.

### Public vs. private
- **Public:** commitment root, solvency result, timestamp, reserve ledger
  sequence.
- **Private by default:** individual balances, total liability `L`, total reserve
  `R`. `L` and `R` exposable only by configuration.

### Interface
- Solid colors only; no gradients.
- No mock data, placeholders, or TODO markers in rendered surfaces.
- Loading / empty / error states are real, response-driven states.
- Only show fields the contract actually returns.

### Honesty
- The customer ledger is generated and the README says so, with the method.
- The reserve accounts (and their live balances), the contract, the proofs, and
  the inclusion checks are real. Keep that distinction accurate everywhere.
- The reserve *figure* `R` is host-attested and publicly auditable, not proven
  in-circuit. Do not describe it as cryptographically verified, "never asserted",
  or trustless. In-circuit reserve binding and customer-set completeness are
  documented limitations.

---

## Out-of-scope follow-ups (post-submission)

- **In-circuit reserve binding** — bind `R` to authenticated on-chain state inside
  the proof, instead of accepting a host-attested total. The headline follow-up.
- **Recursive proofs** to scale beyond a single proving run.
- A **Circom + Groth16** prover variant for cheaper on-chain verification.
- **Scheduled, automated re-attestation** with browsable historical attestations.

These are sequenced into a code-grounded plan — exact files, effort, risk, and
exit criteria per item — in [`docs/roadmap.md`](roadmap.md).
