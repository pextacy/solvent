# Roadmap — Solvent

Where Solvent goes after the submission build. This document is grounded in the
**current code**, not aspiration: each item names the exact place the gap lives
today and the concrete path to close it. It extends the limitations listed in
[`docs/docs.md`](docs.md) §10 with integration detail.

The ordering is by leverage, not by ease. The north star is a single sentence:

> **Move the reserve figure `R` from a host-attested input onto the proof's
> critical path — the one trust gap every production proof-of-reserves still
> leaves open.**

---

## Where the project stands today

A code-level pass (June 2026) puts the maturity exactly where the honest framing
in the docs says it is:

- **The backend is production-shaped and real.** The workers (prover orchestrator,
  cron scheduler, attestation indexer, reserve monitor) and the operator/admin
  REST surface contain no stubs, mocks, or simulated paths. The prover worker
  invokes the real `solvent submit` host binary
  ([`backend/src/workers/prover.rs:136`](../backend/src/workers/prover.rs)) with a
  one-hour timeout and mirrors the resulting on-chain attestation; the scheduler
  fires schedules with an exactly-once compare-and-swap; the indexer reads the
  contract over the Stellar CLI. **No roadmap work is needed here.**
- **The gaps are concentrated in the zero-knowledge core and the reserve model** —
  the load-bearing parts. That is the right place for them to be, and the right
  place to invest.

Everything below targets that core.

---

## What makes Solvent stand out — and the one thing that would make it definitive

Solvent already does what the major exchanges' Merkle-tree proof-of-reserves does
**not**: it proves, in zero-knowledge, that every committed balance is
non-negative (closing the under-reporting hole) and that `R ≥ L`, while keeping
balances, `L`, and `R` private. That alone is ahead of a plain Merkle-sum tree.

The single thing that would make it definitive is **R1 — in-circuit reserve
binding**. Today `R` is the one number the proof takes on trust. Closing that is
the headline.

---

## R1 — In-circuit reserve binding *(the #1 open item)*

> **Status: Tier 1 SHIPPED.** `R` is now derived **in-circuit** by summing the
> per-account reserve balances. The host can no longer supply a pre-summed total —
> only the components — so a proof can never commit a reserve figure that is not
> the sum of its declared parts. Tier 2 (`bucketListHash` binding) remains open.

**Problem (the original design, now superseded by Tier 1).** `R` used to enter the
circuit as a single host-supplied integer:

- ~~`GuestInput.reserve_total: u64`~~ — replaced by `GuestInput.reserve_balances:
  Vec<u64>` ([`crypto/src/lib.rs`](../crypto/src/lib.rs)).
- The guest used to assert only `reserve_total >= liability`; it now sums
  `reserve_balances` in-circuit (with checked overflow) and asserts the derived
  `R >= liability` ([`guest/methods/guest/src/main.rs`](../guest/methods/guest/src/main.rs)).
- The host used to sum the per-account balances into one `r.total` before the
  guest saw them; it now feeds the per-account balances through to the circuit
  ([`host/src/main.rs`](../host/src/main.rs)). (The `reserve_total=` figure on the
  host's stdout line is retained for display and for the backend prover worker's
  log parser; it is informational, not what the proof trusts.)

The proof previously said "`R ≥ L` for the `R` I was handed." After Tier 1 it says
"`R ≥ L` for the `R` I summed from these per-account balances." The per-account
balances are still host-attested (the zkVM cannot read Stellar), and the journal
stays minimal (root, solvency, timestamp, `reserve_sequence`) — auditability of
`R` rests on the **published reserve-account list re-read at the bound
`reserve_sequence`**, not on a journal breakdown. Tier 2 closes the remaining gap.

**Why it stands out.** Every production PoR — Binance, Kraken, Phemex — and even
most ZK PoR designs either self-attest the reserve side or lean on an auditor.
Binding `R` to authenticated on-chain state *inside the proof* is rare and is the
project's own stated #1 limitation. Closing it is the difference between "trust
the custodian's number, audit it later" and "the number is proven."

**Integration path — two tiers, ship the first regardless.**

- **Tier 1 — per-account `R`, summed in-circuit (low risk, ~half a day). ✅ DONE.**
  `GuestInput` now carries `reserve_balances: Vec<u64>` instead of a pre-summed
  `reserve_total`. The guest sums `R` itself (checked overflow, non-empty assert).
  This does not yet bind `R` to the chain, but it removes the "host typed a total"
  step: `R` is a value the guest computed from disclosed, individually-auditable
  accounts. It is also the input-shape prerequisite for Tier 2.
  - Done in: `GuestInput` ([`crypto/src/lib.rs`](../crypto/src/lib.rs)),
    the guest read/sum ([`guest/methods/guest/src/main.rs`](../guest/methods/guest/src/main.rs)),
    the host assembly ([`host/src/main.rs`](../host/src/main.rs)).
  - **Deliberately not done** (kept journal/contract untouched, honoring "keep
    public outputs minimal"): committing the per-account breakdown or its hash to
    the journal `PublicOutputs`. Auditability instead rests on the published
    account list + the bound `reserve_sequence`. Revisit if/when Tier 2 lands,
    since Tier 2 changes the journal anyway.
  - **Operational note:** changing the guest changes its image id, so a contract
    pinned to the old image id rejects new proofs. Redeploy (or repin) the
    contract to the new image id before submitting — the existing reprove/redeploy
    flow already does this.

- **Tier 2 — bind each reserve balance to `bucketListHash` (high risk, headline). FOUNDATION SHIPPED.**
  Stellar's `LedgerHeader` carries `bucketListHash`, the hash of every ledger
  object (accounts and balances included). Pin that hash at the recorded
  `reserve_sequence` as a public input, and have the guest verify each reserve
  account entry's inclusion under it before counting its balance toward `R`.
  Stellar's bucket hashing is SHA-256-based, and RISC Zero ships an accelerated
  SHA-256, so the in-circuit hashing is tractable. The remaining trust collapses
  to a single public value — `bucketListHash` — that anyone re-reads, instead of
  the whole summed figure.
  - **Cryptographic core: DONE + tested.** The in-circuit SHA-256 Merkle inclusion
    verifier is implemented and unit-tested (7 tests) at
    [`crypto/src/bucket.rs`](../crypto/src/bucket.rs) — `verify_sha256_inclusion`,
    `build_sha256_levels`, `sha256_inclusion_proof`. Compiles for the guest
    (riscv32im) and contract (wasm32v1-none) targets. This is the verifier the
    guest calls once per reserve account.
  - **Remaining (the data/protocol plumbing this primitive plugs into):**
    (1) pin `bucketListHash` as a PUBLIC input and commit it to the journal (a
    `PublicOutputs` / `JOURNAL_LEN` + contract change), so a verifier sees which
    on-chain state `R` was bound to; (2) build each reserve account's leaf hash +
    inclusion path from a Stellar history archive (XDR `BucketEntry`) in
    stellar-core's exact convention. `scripts/tier2/spike_bucketlist.sh` confirms
    the public anchor (`bucketListHash`) is obtainable from real ledger headers and
    enumerates this remaining work.
  - **Spike (de-risked).** `scripts/tier2/spike_bucketlist.sh` reads the latest
    ledger's `header_xdr` and points at the `bucketListHash` field; the remaining
    cost is the `BucketEntry` proof construction and in-circuit cycle measurement.
  - Explicitly **out of scope:** authenticating the header itself via SCP quorum
    signatures. `bucketListHash` stays a pinned, reproducible public input. That
    is the honest boundary and it is still a large improvement.

**Exit criteria.**
- Tier 1 ✅: `R` is derived in-circuit from per-account reserve balances (verified
  end to end — a live 3-account testnet read summed in the guest to
  `R = 300000000000` stroops with `solvent = true`, host root == guest root). The
  attestation does **not** carry an on-chain breakdown commitment (journal kept
  minimal); auditability rests on the published account list + bound sequence.
  README/docs reserve framing updated from "host-attested total" to
  "in-circuit-summed from per-account host-attested balances."
- Tier 2: a proof verifies each reserve balance's inclusion under a pinned
  `bucketListHash`, and a tampered balance fails to prove. The README reserve
  framing moves to "bound to on-chain state under a published header hash."

---

## R2 — Multi-asset reserves

**Problem (in the code today).** The reserve read is native-XLM only, in two
places, and other assets are silently dropped:

- Host: `if b["asset_type"].as_str() == Some("native")`
  ([`host/src/reserves.rs:133`](../host/src/reserves.rs)).
- Backend: the same filter ([`backend/src/stellar/horizon.rs:114`](../backend/src/stellar/horizon.rs)).
- `ReserveRead.total_stroops: u64` is a single number, and the web
  `ReservesPanel` renders everything as XLM.

**Why it stands out.** Real custodians hold many assets. Single-asset PoR is a toy
by comparison; multi-asset coverage is table stakes for a real deployment.

**Integration path.** Extend the reserve read to walk every `balances` entry
(`credit_alphanum4` / `credit_alphanum12` with `asset_code` + `asset_issuer`, and
Soroban SAC token balances), keeping a per-asset total. Then prove **per-asset
coverage** — `R_asset ≥ L_asset` for each asset the ledger denominates — which
needs no price oracle and keeps the proof clean. (A single fiat-denominated `R`
via a price source is possible but introduces an oracle trust assumption; document
it honestly if taken.) The DB already stores `reserve_snapshots.per_account` as
JSON, so a per-asset field is additive; the frontend gains a per-asset breakdown
table.

**Effort / risk.** Medium / low — no new cryptography on the per-asset-coverage
path.

**Exit criteria.** A custodian with two distinct Stellar assets gets a correct
attestation that proves coverage for each, with a per-asset breakdown shown in the
UI.

---

## R3 — Finish the deferred end-to-end run, with measured scale

**Problem (in the code today).** The heavy real proof is gated behind `RUN_E2E=1`
and has never been run at scale on the dev machine; the tree is built in a single
pass with no explicit size cap ([`crypto/src/lib.rs:176`](../crypto/src/lib.rs)).
The 10,000-account measured timing the docs call for is still missing.

**Why it stands out.** "We proved 10k real accounts on testnet in N minutes" is a
concrete, checkable claim that most hackathon PoR projects cannot make.

**Integration path.** This is a compute problem, not a code problem: RISC Zero
continuations already handle unbounded input size automatically. Wire the prover
worker's environment to a remote prover (`RISC0_PROVER=bonsai` + `BONSAI_API_*`),
run a real 10k-account Groth16 attestation on testnet end to end, and record the
**measured** timing in the README. No claimed-but-untested numbers.

**Effort / risk.** Medium / low on code; cost is compute (Bonsai or a GPU box).

**Exit criteria.** A real 10k-account attestation is written on-chain, included and
excluded leaves verify through the UI, and the README carries the measured proving
time.

---

## R4 — Optional disclosure of `R` / coverage ratio

**Problem (in the code today).** The journal commits only
`root ‖ solvent ‖ timestamp ‖ reserve_sequence` (45 bytes,
[`crypto/src/lib.rs:479`](../crypto/src/lib.rs)); `L` and `R` are always private.
The docs say `R` is "exposable by configuration," but no such path is implemented.

**Integration path.** Add an opt-in public commitment of `R` (or a coverage ratio
band) that a custodian can enable, surfaced as an extra journal field the contract
stores. Small, additive change to the guest and contract.

**Effort / risk.** Small / low.

**Exit criteria.** A custodian can opt to publish `R`; the figure appears in the
attestation and the dashboard, and stays absent (private) when not opted in.

---

## R5 — Customer-set completeness

**Problem (in the code today).** The guest enforces only strictly-increasing
ledger IDs as a uniqueness proxy
([`guest/methods/guest/src/main.rs:26`](../guest/methods/guest/src/main.rs)).
Nothing binds the committed ledger to "every customer, none omitted or
duplicated." Here the ledger is generated, so it is moot — but it is a real
production trust assumption.

**Integration path.** Full cryptographic completeness is hard. A practical first
step is a **challenge surface**: publish the committed root on-chain and give a
customer whose inclusion check returns `false` a way to flag it, turning silent
omission into a public dispute. This is more product than circuit work.

**Effort / risk.** Medium / —. Lower priority than R1–R3.

**Exit criteria.** A customer can dispute a missing inclusion against a published
root, and the dispute is visible.

---

## R6 — Public verifiability surface (embeddable proof)

**Problem (in the code today).** The proof is real but not portable: there is no
artifact a custodian can embed elsewhere or a customer can carry away.

**Integration path.** Two additive surfaces, both reading existing data:
- An embeddable live **solvency badge** (`GET …/badge.svg`) backed by the latest
  attestation — the shields-style trust signal commercial PoR vendors sell, but
  with a real ZK proof behind it.
- A **downloadable inclusion receipt** (leaf + Merkle path + root + attestation id
  + contract address) so a customer can re-verify independently, offline or later.

**Effort / risk.** Small / low. Strong demo value; no proving required.

**Exit criteria.** A badge embeds and updates from live attestation data; a
customer can download and independently re-verify their inclusion receipt.

**Status — shipped (2026-06-28).** Both surfaces are live and validated against the
deployed testnet contract:
- **Embeddable badge.** `GET /v1/custodians/:slug/badge.svg`
  ([`backend/src/api/badge.rs`](../backend/src/api/badge.rs)) renders a solid-color
  (no-gradient) SVG from the latest mirrored attestation — green `covered ✓` while
  the contract holds a solvent attestation, red/gray otherwise. The web app proxies
  it same-origin at `/api/badge` and the dashboard shows a copyable embed snippet
  ([`web/app/components/SolvencyBadge.tsx`](../web/app/components/SolvencyBadge.tsx)).
- **Independently-verifiable receipt.** The inclusion check now returns a portable
  receipt (leaf, Poseidon2 Merkle path, attested root, attestation id, contract id,
  network) plus the exact `stellar contract invoke … check_inclusion …` command
  that reproduces the verdict on-chain. The `/verify` page offers it as a JSON
  download. Verified end to end: running a receipt's own command returns `true` for
  a committed leaf and `false` for a wrong balance — the chain decides, not the
  server.
- **Reserve-audit view.** The same "verify yourself" idea for the reserve side:
  `GET /v1/custodians/:slug/reserves/audit`
  ([`backend/src/api/reserves.rs`](../backend/src/api/reserves.rs)) and a `/reserves`
  panel ([`web/app/components/ReserveAudit.tsx`](../web/app/components/ReserveAudit.tsx))
  list each reserve account with a direct Horizon link to re-read it and the
  attestation's bound reserve sequence. This operationalizes the auditability that
  makes the host-attested `R` checkable (docs §3.3 / §7) — verified end to end: an
  account's live Horizon balance reproduces the audited figure and is unmodified
  since the bound sequence.

---

## Shipped: on-chain consumer, monitoring, and integration

Beyond R1–R6, a set of features that make the proof *do work* and make Solvent
consumable — all live on testnet and validated end to end:

- **Multi-asset reserves (R2, read + disclosure).** The reserve read (host and
  backend) now walks **every** asset each reserve account holds (native +
  `credit_alphanum4/12`), persists a per-asset breakdown (migration `0002`), and
  surfaces it in the coverage/audit APIs and the reserves UI. Native XLM (the
  liability asset) counts toward coverage; other assets are disclosed in full.
  Per-asset *coverage proof* and Reflector valuation remain the next step.
- **Reserve-control proofs (anti-borrowed-address).** A custodian proves it
  controls each reserve account by signing a challenge bound to
  `(custodian, account, sequence)` with the account key; the backend verifies the
  ed25519 signature against the strkey-decoded public key
  ([`backend/src/stellar/control.rs`](../backend/src/stellar/control.rs), 6 tests),
  records it (migration `0003`), and the reserve-audit view shows a per-account
  "✓ proven" control badge. A `reserve_sign` helper signs offline. Directly
  answers the "observed/borrowed address" critique of every PoR scheme.
- **Client-side inclusion verifier (privacy/trustlessness).** A pure-TypeScript
  Poseidon2-over-BN254 port ([`web/lib/poseidon2.ts`](../web/lib/poseidon2.ts),
  constants auto-generated from the Rust crate) recomputes the Merkle root **in the
  customer's browser** from their receipt and compares to the attested root — no
  server trust. A self-check asserts it reproduces the crate's pinned
  `TEST_VECTOR` byte-for-byte (`npm run verify-poseidon`). Surfaced on `/verify`.
- **RWA/stablecoin gate token + mainnet path.** The issuer gate is now a real (if
  minimal) token — solvency-gated `mint` plus `balance`/`transfer`/`burn`
  (10 tests) — and `scripts/mainnet/` + `scripts/gate/deploy_gate.sh` provide the
  mainnet deploy path (refuses placeholders; one external step: a funded mainnet
  account + mainnet verifier, documented).
- **Issuer gate (on-chain consumer).** A second Soroban contract
  ([`gate/`](../gate/), deployed at
  `CAM6U4TQ5NE67WQRRMJCT7EZZBNCQYIGFJIHN5W5SBWMFMOF2EXUWGEV`) that cross-contract-calls
  Solvent's `latest()` and **only mints while the attestation is solvent and fresh** —
  reverting with `NotSolvent` / `StaleAttestation` / `NoAttestation` otherwise. The
  proof is on the critical path of issuance, not a dashboard widget. Unit-tested
  (5 cases) and proven live: a real on-chain mint succeeded while solvent, binding
  the minted batch to the attested root. Surfaced at `/issuer`.
- **Coverage monitoring & alerts.** `GET /v1/custodians/:slug/alerts` derives real
  signals (insolvent, stale attestation, reserves moved/predate the bound sequence)
  from on-chain-mirrored state, with an auto-refreshing dashboard banner.
- **Premium monitoring tier: signed webhook alerts + solvency SLA.** Two
  commercial surfaces built entirely on the existing on-chain-mirrored state (no
  guest/contract/image-id change):
  - **Webhook alerts (the paid feature).** Operators register HTTPS endpoints
    (`POST/GET/DELETE /v1/custodians/:slug/webhooks`, operator-scoped); a
    `webhook_dispatcher` worker fires a POST whenever the custodian's
    solvency-alert *status transitions* — using the **same**
    [`domain::alerts`](../backend/src/domain/alerts.rs) computation as the public
    `/alerts` read, so push and pull never disagree. Each payload is HMAC-SHA256
    signed with a per-endpoint secret (`X-Solvent-Signature`, shown once at
    creation like an API key). Delivery is at-least-once with bounded exponential
    backoff and a queryable per-attempt log
    (`…/webhooks/deliveries`). Operators can also send a signed `webhook.test`
    event on demand (`POST …/webhooks/:id/test`) to verify their receiver without
    waiting for a real transition — delivered synchronously with the result
    reported back. Targets are validated to public HTTPS at
    registration (loopback/private/metadata addresses rejected; the deliverer
    follows no redirects) as an SSRF guard. Migration `0004`; surfaced in the
    operator console.
  - **Solvency SLA / trust score (the public adoption driver).**
    `GET /v1/custodians/:slug/sla` aggregates the mirrored attestation history into
    a verifiable track record — solvency rate (bps), current/longest solvent
    streak, freshness — that a counterparty can reproduce from the same on-chain
    data. Shown as a "Solvency track record" card on the dashboard (hidden until
    the first attestation, so an empty history never shows a misleading 0%), and as
    an **embeddable SLA badge** (`GET …/sla-badge.svg`, solid-color, no-gradient):
    green when the latest proof is solvent and fresh, amber when solvent-but-stale,
    red when insolvent — the README/site trust signal commercial PoR vendors sell.
- **Usage-based billing foundation.** Every authenticated per-custodian request is
  metered by an in-memory [`UsageMeter`](../backend/src/usage.rs) (a single map
  increment on the hot path) that a `usage_flush` worker drains every interval into
  a durable per-key, per-UTC-day `api_usage` rollup (migration `0005`). Operators
  read it at `GET /v1/custodians/:slug/usage?days=N` (total + daily series +
  per-key breakdown), surfaced as an "API usage" panel with a 7/30/90-day toggle in
  the operator console. The counts are real (counted requests, not estimates) and
  are the exact basis a usage-based plan would bill from. Revoked keys retain their
  usage (revoke is a timestamp, not a delete).
- **Subscription plan tiers + quota enforcement.** Each custodian carries a `plan`
  (`free` / `pro` / `enterprise`, migration `0006`, default `free`).
  [`domain::plan`](../backend/src/domain/plan.rs) is the single source of truth for
  tier limits; today it gates the **webhook-endpoint count** (free 1, pro 10,
  enterprise unlimited), enforced at registration — exceeding it returns
  `402 Payment Required` with an upgrade hint. An admin moves a tenant between
  tiers (`PUT /v1/admin/custodians/:slug/plan`, surfaced as a per-row plan selector
  in the admin console). Unknown plan values resolve to the most restrictive
  limits, so a bad value can never grant more than `free`. Together with usage
  metering this is a complete, enforceable monetization model — not a placeholder.
- **Transparency report & log.** A consolidated, downloadable
  `GET …/transparency` artifact (verdict + reserves + freshness + disclaimer), and a
  merged attestation/reserve event log at `/attestations`.
- **Integration surface.** An interactive public-API explorer (`/integrate`) that
  runs each read-only endpoint live, and a dependency-free **embeddable widget**
  (`/widget.js`, CORS-enabled) any site drops in to show live, on-chain-backed
  solvency status — positioning Solvent as infrastructure other apps consume.

## Suggested sequencing

A path that de-risks the headline while always leaving a shippable result:

1. ~~**R1 Tier 1** (per-account, in-circuit-summed `R`)~~ ✅ **DONE** — fixed the
   reserve narrative and laid R1 Tier 2's foundation.
2. **R2** (multi-asset, per-asset coverage) — real-world depth, low risk, strong
   in a demo. **← next**
3. **R1 Tier 2 spike** — one day of feasibility on `bucketListHash` inclusion. If
   green, build it: this is the definitive feature. If red, R1 Tier 1 + R2 already
   stand on their own.
4. **R3** (measured 10k E2E) whenever compute is available — it is independent of
   the above and pure credibility.
5. **R4 / R6** as polish; **R5** last.

---

## Honesty boundary (unchanged)

This roadmap does not relax any of the project's hard rules. The non-negative leaf
constraint stays mandatory; the guest and contract keep identical Poseidon2
parameters; no performance number is recorded that has not been measured at the
real ledger size; and until R1 Tier 2 lands, the docs continue to state plainly
that `R` is host-attested and audited by re-read, not proven in-circuit. The proof
stays on the critical path — every item above either keeps it there or moves more
onto it.
