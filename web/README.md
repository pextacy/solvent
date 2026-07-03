# Solvent — web app

Next.js (App Router) frontend for Solvent. A **thin frontend over the Solvent
backend API** (`backend/`): it holds no database or contract credentials of its
own. The backend is the single integration point — it owns Neon, the contract
reads, the inclusion-path assembly, and the prover.

## Surfaces

### Public dashboard (`/`)

All values are driven by real responses from the backend (which reads the
contract — the source of truth — on Stellar testnet).

1. **Latest attestation** — status, timestamp, commitment root, prover account,
   reserve ledger sequence, plus live backend/index health.
2. **Contract integrity** — the pinned RISC Zero verifier and guest image id,
   admin, attestation count, pause state, interface version.
3. **Live reserves** — total reserves (XLM), the bound ledger sequence, the
   per-account breakdown, and the reserve snapshot history.
4. **Attestation history** — mirrored on-chain attestations, newest first.
5. **Inclusion check** — a customer enters their identifier and balance; the
   backend assembles their Merkle path and the contract's `check_inclusion`
   recomputes it against the attested root on-chain. The verdict is shown exactly
   as the contract returns it.

### Operator / admin console (`/operator`)

A single page that drives the backend's authenticated endpoints. Paste a
per-custodian operator API key (or the admin key); it is held only in the browser
tab and sent as a Bearer token — the backend enforces auth and scope.

- **Reserve accounts** — list, add, remove; take a live snapshot.
- **Ledgers** — list, create from entries, commit (build the Merkle tree).
- **Proof runs** — list, trigger, inspect status / logs / result.
- **Schedule** — view and set the cron schedule for automated re-attestation.
- **Controls** — pause / unpause submissions.
- **Admin** (admin scope) — onboard custodians, issue and revoke API keys.

## What is real vs. generated

- **Real:** the attestation, the commitment root, the inclusion verdict, the
  reserve balances — all from the contract / live reads on Stellar testnet.
- **Generated:** the customer ledger (`ledger/`) and the Merkle nodes derived from
  it. Neon (owned by the backend) stores only this generated data and a mirror of
  the real on-chain attestations. The contract is the source of truth.

No mock data; loading / empty / error states are real, response-driven states.
Solid colors only — no gradients.

## Architecture

```
browser ─► /api/attestation ─┐
          /api/inclusion     ├─► Solvent backend (/v1/custodians/:slug/…) ─► contract + Neon
          /api/backend/[…]  ─┘     (the backend owns the chain reads, the
          /api/meta                 inclusion-path assembly, and the prover)
```

- `app/api/attestation` — reshapes the backend's latest attestation, contract
  info, history, coverage, reserve history, and health into the dashboard payload.
- `app/api/inclusion` — validates input and proxies the backend's on-chain
  inclusion check.
- `app/api/backend/[...path]` — authenticated passthrough to the backend's `/v1`
  API (forwards the Bearer key); the operator/admin console talks to this.
- `app/api/meta` — exposes the non-secret custodian slug to the console.
- `lib/config.ts` — backend URL + custodian slug (read lazily). `lib/ratelimit.ts`
  — per-IP fixed-window limiter. `lib/errors.ts` — error formatting.

## Setup & run

```bash
cd web
npm install
cp .env.example .env.local   # set SOLVENT_BACKEND_URL and SOLVENT_CUSTODIAN_SLUG
npm run dev                  # http://localhost:3000
```

## Environment

| Variable | Purpose |
|----------|---------|
| `SOLVENT_BACKEND_URL` | Base URL of the Solvent backend (default `http://localhost:8080`) |
| `SOLVENT_CUSTODIAN_SLUG` | The custodian slug to display (created via the backend admin API) |

The web app needs only the backend; it never connects to Neon or the chain
directly.
