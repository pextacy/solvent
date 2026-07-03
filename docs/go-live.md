# Go-live runbook — Solvent

What is verified-ready to ship, and the exact remaining steps. Grounded in the
current code, not aspiration. Pairs with `docs/roadmap.md` (where the project
goes next) and `docs/docs.md` §8/§10 (security notes + limitations).

---

## 1. Verified production-ready (no action needed)

All checks below were run and are green; CI enforces them on every push.

| Area | Evidence |
|---|---|
| Build | `cargo build --release` produces `solvent-backend` (9.5M) + `solvent` prover (9.8M) clean |
| Tests | crypto 62, contract 43, gate 11, backend 25, ledger 8 — all pass |
| Lint/format | `cargo fmt --check` + `cargo clippy --all-targets -D warnings` clean on all 5 crates |
| Soroban Wasm | `contract` + `gate` build for `wasm32v1-none` |
| Web | `tsc --noEmit` + `next build` clean |
| Containers | `backend/Dockerfile` + `web/Dockerfile`: multi-stage, non-root, `tini`, `HEALTHCHECK` on `/health/ready` |
| Deploy scripts | all 11 pass `bash -n` + `shellcheck -S warning` |
| Dependencies | `cargo audit` clean (sole advisory `rsa`/RUSTSEC-2023-0071 is not in the build graph — justified ignore in `backend/.cargo/audit.toml`) |
| Runtime ops | graceful shutdown (Ctrl-C + SIGTERM, 30s worker drain), auto-migrations on boot, `RUST_LOG`-configurable logging |
| CI | 6 jobs: `rust`, `web`, `docker` (main-only), `security-audit`, `shellcheck`, `heavy-proof` (gated) |

Security hardening already applied: gate issuer-auth (mint requires the pinned
issuer), gate future-timestamp guard, contract canonical-encoding guard,
`ADMIN_API_KEY` ≥32, `PUBLIC_ROUTES` completeness, reserve-read parity fix. Admin
trust mitigation (run admin as a Stellar multisig + monitor `VerifierRotated` /
`ImageIdRotated`) is documented in `docs/docs.md` §8.

## 2. Pre-deploy checklist (operator actions)

- [ ] Provision Neon Postgres; set `DATABASE_URL` (migrations run on first boot).
- [ ] Generate `ADMIN_API_KEY` (`openssl rand -hex 32`); set every var in `backend/.env.example`.
- [ ] Put the backend behind a TLS-terminating proxy/CDN; set `BIND_ADDR=0.0.0.0:8080`, `TRUST_PROXY_HEADER=true`, and an explicit `CORS_ALLOW_ORIGINS`.
- [ ] Install the `stellar` CLI in the runtime image; mount the `solvent` host binary and point `SOLVENT_HOST_BIN` at it (only the prover worker needs it).
- [ ] Set the contract admin to a multisig account; wire alerting on the rotation events.

## 3. Remaining items — each needs ONE input only you can provide

These are documented roadmap enhancements, not blockers for a testnet/demo launch.
Each is staged so it is one step from done once you provide the input. I will not
fabricate an unmeasured number, ship unverified crypto, or redeploy a live contract
without your go-ahead — so each waits on you here.

| # | Item | What only you can provide | Then I will |
|---|---|---|---|
| 1 | **R3 — measured 10k proof** | `BONSAI_API_KEY` + `BONSAI_API_URL` (or a GPU box) | Run a real 10k-account attestation on testnet end-to-end and record the **measured** time in the README (config + env passthrough already wired) |
| 2 | **R1 Tier 2 — bind R on-chain** | The stellar-core bucket-entry XDR encoding from the `scripts/tier2/spike_bucketlist.sh` spike (or its green result) | Wire `crypto/src/bucket.rs` (already a tested SHA-256 Merkle primitive) into the guest under a pinned `bucketListHash` |
| 3 | **R2 — per-asset coverage proof** | A go-ahead to extend the guest + a testnet custodian with ≥2 assets to validate against | Prove per-asset `R_asset ≥ L_asset` (the multi-asset reserve *read* is already done both sides) |
| 4 | **Admin timelock (contract)** | Design approval (delay length, cancel semantics) + permission to redeploy the verifier contract | Implement + unit-test a propose/execute timelock on `set_verifier`/`set_image_id` |
| 5 | **Gate issuer-auth go-live** | Permission to redeploy the gate (constructor signature changed) | Run `scripts/gate/deploy_gate.sh` (now takes `--issuer`) and update the `/issuer` page to the new address + issuer-signature requirement |

## 4. Honesty boundary

Until R1 Tier 2 lands, the docs state plainly that `R` is host-attested and audited
by re-read, not proven in-circuit. No performance number is published that has not
been measured at the real ledger size. The customer ledger is generated, not real
customers. The contract is the source of truth. None of the above relaxes these.
