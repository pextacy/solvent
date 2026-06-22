# Solvent — web app

Next.js (App Router) front end for Solvent. Two surfaces, both driven by real
responses:

1. **Attestation view** — the latest on-chain attestation (status, timestamp,
   commitment root, prover account, reserve ledger sequence), read from the
   contract via Soroban RPC. Optionally shows mirrored history from Neon.
2. **Inclusion check** — a customer enters their identifier and balance; a route
   handler assembles their Merkle path from the nodes stored in Neon and the
   contract's `check_inclusion` recomputes it against the attested root on-chain.
   The boolean is displayed exactly as the contract returns it.

Every displayed value comes from a real contract call, a real network read, or
the generated ledger. There is no mock data, and loading / empty / error states
are real, response-driven states. Solid colors only — no gradients.

## What is real vs. generated

- **Real:** the attestation, the commitment root, the inclusion verdict — all
  from the contract on Stellar testnet; the reserve balances behind the proof.
- **Generated:** the customer ledger (`ledger/`), and therefore the Merkle nodes
  derived from it. Neon stores only this generated data and a mirror of the real
  on-chain attestations. The contract is the source of truth.

## Architecture

```
browser ──► /api/attestation ──► Soroban RPC: SolventContract.latest()
        └─► /api/inclusion   ──► Neon: ledger_entries + merkle_nodes  (assemble path)
                              └─► Soroban RPC: SolventContract.check_inclusion(id, balance, path)
```

- `lib/stellar.ts` — read-only contract calls (simulated, never submitted).
- `lib/db.ts` — Neon access (ledger lookup, node fetch, attestation mirror).
- `lib/inclusion.ts` — assembles the inclusion path from stored nodes (index
  arithmetic only; all hashing stays in Rust — the guest that built the tree and
  the contract that recomputes it).

## Setup

```bash
cd web
npm install
cp .env.example .env.local   # fill in DATABASE_URL and confirm the contract id
```

Prepare the database (once), then load the generated data:

```bash
psql "$DATABASE_URL" -f db/schema.sql

# from the repo root: build the tree and emit web/db/seed.sql
cd ../host && cargo run --release -- export --ledger ../ledger/data/ledger.csv
psql "$DATABASE_URL" -f ../web/db/seed.sql
```

`solvent export` prints the commitment root; it must equal the on-chain
attestation root for the same ledger.

## Run

```bash
npm run dev      # http://localhost:3000
```

## Environment

| Variable | Purpose |
|----------|---------|
| `STELLAR_RPC_URL` | Soroban RPC endpoint (default: public testnet) |
| `STELLAR_NETWORK_PASSPHRASE` | network passphrase (default: testnet) |
| `SOLVENT_CONTRACT_ID` | deployed contract id (`APP_ID`) |
| `SOLVENT_READ_ACCOUNT` | funded `G...` account, used only as the simulation source for reads |
| `DATABASE_URL` | Neon connection string |

The attestation view works from the chain alone; Neon is required for the
inclusion check (it serves the path) and for attestation history.
