<div align="center">

# Solvent

### Zero-knowledge proof of solvency on Stellar

A custodian proves on-chain that its reserves cover every customer balance —
that total reserves **R** are at least total liabilities **L** — without
revealing any individual balance, the total liability, or the total reserve.

[![CI](https://github.com/pextacy/solvent/actions/workflows/ci.yml/badge.svg)](https://github.com/pextacy/solvent/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-2d78ff.svg)](LICENSE)
[![Network: Stellar testnet](https://img.shields.io/badge/network-Stellar%20testnet-1a1c20.svg)](https://stellar.expert/explorer/testnet)
[![Proving: RISC Zero](https://img.shields.io/badge/proving-RISC%20Zero%20zkVM-ff2d78.svg)](https://risczero.com)

[Documentation](docs/docs.md) · [Architecture](#architecture) · [Quick start](#quick-start) · [Trust model](#trust-model) · [Status](#project-status)

</div>

---

## What it proves

> Total reserves cover total customer liabilities, every customer balance is
> non-negative, and a given customer's balance is included in the proven set —
> without revealing individual balances, and without revealing the total
> liability or total reserve unless explicitly exposed.

Proofs are generated off-chain in a [RISC Zero](https://risczero.com) zkVM
program and verified by a [Soroban](https://stellar.org/soroban) contract on
Stellar testnet. Verification writes a **solvency attestation** to the ledger.
Anyone can read the latest attestation, and any customer can verify that their
own balance is in the proven set — checked on-chain, against the attested root.

## Highlights

- **The proof is the product.** A Poseidon2 Merkle-sum tree commits the customer
  ledger; the zkVM enforces non-negative balances, sum-consistency up to the
  root, and coverage (`R ≥ L`). Privacy and the sign guarantee are what a bare
  Merkle-sum tree lacks.
- **On-chain verification, not just storage.** The Soroban contract *pins* the
  RISC Zero verifier and the guest program's image id at deployment, so only a
  real proof from this exact program, checked by this exact verifier, can ever be
  attested. The proof stays on the critical path.
- **Live, reproducible reserves.** `R` is read from real Stellar testnet accounts
  at a fixed ledger sequence, and that sequence is bound into the attestation —
  anyone can re-read the same accounts at that sequence and reproduce the figure.
- **Customer inclusion checks.** The contract recomputes a customer's Merkle path
  with native Poseidon2 and confirms inclusion against the latest attested root.
- **Production-shaped backend.** A multi-tenant Rust/Axum service with background
  workers (attestation indexer, proof-run orchestrator, reserve monitor, cron
  scheduler), backed by Neon Postgres, fronted by a Next.js dashboard and
  operator console.
- **Verify it yourself.** An inclusion check returns a portable proof receipt — the
  Merkle path, the attested root, and the exact `stellar` command that reproduces
  the verdict on-chain — so a customer re-verifies against the contract without
  trusting the server. A reserve-audit view does the same for the reserve side:
  every reserve account with a Horizon link to re-read it and the attestation's
  bound sequence. A live, embeddable [solvency badge](docs/roadmap.md)
  (`badge.svg`) carries the proof anywhere, backed by the on-chain attestation
  rather than a self-attested claim.

## Architecture

The proving system is three components and one data source, with an application
and presentation layer on top. The Soroban contract is the source of truth;
Neon holds only mirrors of on-chain data and the generated ledger.

```
customer ledger ─┐
                 ├─► host ─► guest (zkVM) ─► receipt + public outputs ─► contract ─► attestation
reserve balances ┘                                                          ▲   │
   (live from testnet at a fixed ledger sequence)                           │   ▼
customer + path ───────────────────────────────────────────────────────────┘  Neon index ◄─ indexer
                              (inclusion check, native Poseidon2)               │
                                                                                ▼
                          backend (Axum REST API + workers) ──► Next.js web app (dashboard · operator)
```

| Layer | What it does |
|-------|--------------|
| **Guest** (RISC Zero zkVM) | Builds the liability commitment, enforces the constraints, emits a receipt with public outputs. |
| **Host** (off-chain, Rust) | Assembles inputs, reads live reserve balances, runs the prover, submits the receipt. |
| **Contract** (Soroban) | Verifies the receipt, stores the attestation, answers read and inclusion queries. |
| **Backend** (Rust / Axum) | The single integration point: multi-tenant REST API + workers; owns Neon, runs contract reads and inclusion-path assembly. |
| **Web** (Next.js / React) | A thin frontend over the backend — public dashboard + operator/admin console. Holds no chain or database credentials. |

## Repository layout

| Path | Description |
|------|-------------|
| [`crypto/`](crypto/) | Pinned Poseidon2-over-BN254 parameters and the build-blocking test vector. Single source of truth shared by the guest and the contract. |
| [`guest/`](guest/) | RISC Zero guest program: Merkle-sum tree, non-negative leaf constraint, coverage proof, public outputs. |
| [`host/`](host/) | Off-chain driver: reads the ledger, fetches live reserves, runs the prover, submits the receipt. |
| [`contract/`](contract/) | Soroban verifier contract: pins the verifier + image id, verifies receipts, stores attestations, serves inclusion queries, admin / pause / upgrade controls. |
| [`ledger/`](ledger/) | Customer ledger **generator** and the reserve account list. |
| [`backend/`](backend/) | Rust (Axum) service: multi-tenant REST API + background workers, backed by Neon (Postgres). |
| [`web/`](web/) | Next.js (App Router) / React app: public dashboard and operator/admin console. |
| [`docs/`](docs/) | PRD, technical docs, execution plan, and the full phase breakdown. |

## Quick start

> **Prerequisites:** Rust 1.84+, the [RISC Zero toolchain](https://dev.risczero.com/api/zkvm/install)
> (`cargo-risczero`), the [Stellar CLI](https://developers.stellar.org/docs/tools/cli),
> Node.js 20+, and a [Neon](https://neon.tech) (or any Postgres) connection string.

**Run the web dashboard** (a thin frontend over the backend API):

```bash
cd web
cp .env.example .env.local   # point SOLVENT_BACKEND_URL at your backend, set the custodian slug
npm install
npm run dev                  # http://localhost:3000
```

**Run the backend** (REST API + workers; owns Neon and the contract reads):

```bash
cd backend
cp .env.example .env         # set DATABASE_URL, the contract id, and the admin key
cargo run --release          # serves on 127.0.0.1:8080 by default
```

**Build the contract** (Soroban SDK 26 requires the `wasm32v1-none` target):

```bash
cd contract
cargo build --release --target wasm32v1-none
cargo test --release         # 18 unit tests over the contract surface
```

**Prove over a ledger** (off-chain, in `host/`):

```bash
cd host
cargo run --release -- prove   # builds the commitment, proves coverage, submits the receipt
```

Each phase has a reproducible script under [`scripts/`](scripts/) — for example
`scripts/phase6/run_phase6.sh` re-checks the core security properties on any
machine with no proving required. The heavy end-to-end STARK + Groth16 run is
gated behind `RUN_E2E=1` (see [Project status](#project-status)).

## Trust model

Solvent is deliberate about what is proven cryptographically and what rests on a
reproducible, auditable read. Overstating this would undermine the point.

- **The customer ledger is generated**, not drawn from real customers; the
  generator lives in [`ledger/`](ledger/). The reserve accounts, the contract,
  the proofs, and the inclusion checks are **real** on Stellar testnet.
- **What the proof guarantees:** every committed balance is non-negative, the
  committed liability `L` is the true sum of the leaves, and the committed
  reserve total `R` satisfies `R ≥ L`.
- **What it does not:** it does *not* prove that `R` equals the real on-chain
  reserves. The zkVM cannot read Stellar, so `R` is a value the host feeds into
  the guest — a **host-attested input**, made auditable by binding the reserve
  ledger sequence into the attestation. Anyone can re-read the same accounts at
  that sequence and confirm the figure; the reserve side rests on that
  reproducible read plus trust in the host, not on the proof itself.
- **Customer-set completeness** (that the committed ledger contains every
  customer, with none omitted or duplicated) is asserted by whoever builds the
  ledger, not enforced by the proof. Here the ledger is generated, so the
  question is moot — but it would be a real trust assumption in production.

Full in-circuit reserve binding — proving `R` against authenticated on-chain
state *inside* the circuit — is documented future work, not something this build
claims. See [§3.3](docs/docs.md) and [§10](docs/docs.md) of the technical docs.

## Project status

Built for **Stellar Hacks: Real-World ZK**, on Stellar testnet throughout.

| Phase | Scope | Status |
|-------|-------|--------|
| 0 | Environment & foundations | ✅ Contract deployed and invocable on testnet |
| 1 | On-chain verification path | ✅ Known-good Groth16 receipt verifies via the contract; tampered receipt rejected |
| 2 | Solvency guest | ✅ Built & executor-validated; negative leaf blocks proving |
| 3 | Verifier contract & storage | ✅ Built & deployed; pins verifier + image id; 18 unit tests |
| 4 | Reserve binding | ✅ Host-attested, publicly auditable (live read at a fixed sequence) |
| 5 | Inclusion check & frontend | ✅ Code complete; backend REST API + Next.js dashboard |
| 6 | Hardening & final pass | ◑ Security properties reproducible; heavy E2E run gated behind `RUN_E2E=1` |

The final end-to-end run — a real STARK + Groth16 proof over the live reserves,
submitted on-chain — is CPU-heavy (~hours on an M3, no local GPU). To run it off
the local machine, point RISC Zero's prover at a remote backend
(`RISC0_PROVER=bonsai` + `BONSAI_API_*`), no code change required.

See [`docs/phases.md`](docs/phases.md) for the full phase plan, exit criteria,
and measured Phase 1 results.

## Deployed on testnet

| Artifact | Address |
|----------|---------|
| Solvent contract | `CC6NJIWXWAZA3PJB3A76MLY6W7CNTBGYLWUZGYT754BYW3LWHUM4UCGQ` |
| RISC Zero verifier ([Nethermind](https://github.com/NethermindEth/stellar-risc0-verifier)) | `CDUKKEFHXSERU4BKO73EIG4FA7OUVD3NGD7K2XEQZ2775NH2BQF3CEEE` |
| Example issuer gate ([`gate/`](gate/)) — only mints while solvent | `CAM6U4TQ5NE67WQRRMJCT7EZZBNCQYIGFJIHN5W5SBWMFMOF2EXUWGEV` |

> Testnet state can be reset; redeploy with `scripts/phase1/deploy.sh`. Current
> addresses live in `scripts/deployments.env`, which is gitignored — on a fresh
> clone, `cp scripts/deployments.env.example scripts/deployments.env` and fill in
> your ids before running any `scripts/phase*/` flow.

## Documentation

- [`docs/docs.md`](docs/docs.md) — technical documentation (cryptographic design, contract interface, data formats, security notes).
- [`docs/prd.md`](docs/prd.md) — product requirements.
- [`docs/plan.md`](docs/plan.md) — execution plan and stack.
- [`docs/phases.md`](docs/phases.md) — full phase breakdown with exit criteria.
- [`docs/roadmap.md`](docs/roadmap.md) — post-submission roadmap: code-grounded gaps and the path to in-circuit reserve binding.

## License

Released under the [MIT License](LICENSE).
