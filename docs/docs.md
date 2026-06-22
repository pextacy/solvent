# Docs — Solvent

Technical documentation for the zero-knowledge proof of solvency on Stellar.

## 1. Overview

Solvent proves the statement:

> Total reserves cover total customer liabilities, every customer balance is
> non-negative, and a given customer's balance is included in the proven set —
> without revealing individual balances, and without revealing the total
> liability or total reserve unless explicitly exposed.

The proof is generated off-chain in a RISC Zero zkVM program and verified by a
Soroban contract on Stellar testnet. Verification writes an attestation to the
ledger. Customers verify their own inclusion against the attestation's
commitment root.

## 2. Architecture

The proving system is three components and one data source, with a presentation
layer on top:

1. **Guest program** (RISC Zero zkVM). Builds the liability commitment, enforces
   the constraints, and produces a receipt with public outputs.
2. **Host driver** (off-chain, Rust). Assembles inputs, reads live reserve
   balances, runs the prover, and submits the receipt to the contract.
3. **Verifier contract** (Soroban). Verifies the receipt, stores the
   attestation, and answers read and inclusion queries.
4. **Stellar testnet**. Holds the real reserve accounts and the attestation.

Presentation layer:

5. **Web app** (Next.js / React). Renders the attestation view and the customer
   inclusion check. Next.js route handlers read the contract via Stellar RPC and
   assemble inclusion paths.
6. **Database** (Neon / Postgres). Indexes on-chain attestation history and
   stores the generated customer ledger and the Poseidon2 Merkle-sum tree nodes
   used to assemble inclusion paths. Neon holds only derivations of real
   artifacts; the contract remains the source of truth.

Flow:

```
customer ledger ─┐
                 ├─► host ─► guest (zkVM) ─► receipt + public outputs ─► contract ─► attestation
reserve balances ┘                                                          ▲   │
   (live from testnet at fixed ledger sequence)                             │   ▼
customer + path ───────────────────────────────────────────────────────────┘  Neon index ◄─ indexer
                              (inclusion check, native Poseidon2)               │
                                                                                ▼
                                            Next.js web app (attestation view + inclusion check)
```

## 3. Cryptographic design

### 3.1 Liability commitment

Customer balances are committed in a Poseidon2 Merkle-sum tree. Each leaf holds a
customer identifier and a balance. Each internal node holds the Poseidon2 hash of
its children together with the sum of their subtree balances. The root holds the
total liability `L` and a digest that binds the entire set.

A Merkle-sum tree gives two properties at once: a customer can prove inclusion of
their leaf with a path, and the root sum is the total liability. The
zero-knowledge layer adds the privacy and the sign guarantee that a bare
Merkle-sum tree lacks.

### 3.2 Constraints proven in the guest

- **Non-negative leaves.** Each leaf balance is range-checked to be non-negative.
  This closes the under-reporting attack where negative leaves shrink the
  reported liability.
- **Consistent sums.** Each internal node's sum equals the sum of its children,
  up to the root, so `L` is the true sum of the committed balances.
- **Coverage.** `R >= L`, where `R` is the reserve total.

### 3.3 Reserve binding

`R` is the sum of the balances of a fixed set of Stellar reserve accounts, read
from the network at a fixed ledger sequence. The host passes these balances and
the sequence into the guest as authenticated inputs, and the sequence is recorded
with the attestation. The reserve figure therefore cannot be asserted without
on-chain backing that anyone can re-read.

### 3.4 Public versus private

- Public outputs: the commitment root, the solvency result, the attestation
  timestamp, and the reserve ledger sequence.
- Private by default: individual balances, the total liability `L`, and the total
  reserve `R`. `L` and `R` can each be exposed by configuration when a deployment
  wants to publish the headline figures.

### 3.5 Hash interoperability

The Merkle tree is hashed with Poseidon2 over the BN254 scalar field. The guest
program and the contract's native Poseidon2 host function must use identical
parameters so that roots and paths agree on both sides. Before constructing any
tree, both implementations are checked against a shared test vector and must
produce the same digest. The exact host function signature and parameters are
taken from the Stellar SDK documentation for the deployed protocol version.

## 4. Verifier contract interface

The contract is the source of truth. The Next.js web app and the Neon indexer are
consumers of these functions: the indexer mirrors `latest()` results into Neon for
fast history reads, and the inclusion-check route handler calls `check_inclusion`
with a path it assembled from the Merkle nodes in Neon.

The contract design exposes the following functions. Types are described in
plain terms; the concrete signatures follow the Soroban SDK.

### `submit(receipt, public_outputs, prover) -> attestation_id`
Verifies the RISC Zero receipt through the RISC Zero Stellar verifier and checks
that the public outputs are bound to the receipt. On success, stores an
attestation record and returns its identifier. Rejects an invalid receipt.

### `latest() -> attestation`
Returns the most recent stored attestation: solvency result, timestamp,
commitment root, prover account, and reserve ledger sequence.

### `check_inclusion(leaf, path) -> bool`
Recomputes the Merkle path from the given leaf using the native Poseidon2 host
function and returns whether it resolves to the root of the latest attestation.
Returns true for an included leaf and false otherwise.

Stored attestation record:

- `result` — solvency outcome.
- `timestamp` — when the attestation was written.
- `root` — liability commitment root.
- `prover` — account that submitted the proof.
- `reserve_sequence` — ledger sequence at which reserves were read.

## 5. Data formats

### 5.1 Customer ledger

A row-oriented file where each row is a customer identifier and a non-negative
balance. The ledger is generated for the submission rather than drawn from real
customers; the generator is part of the repository and the README documents it.
The asset side, the contract, the proofs, and the inclusion checks are real; only
the customer ledger is generated.

### 5.2 Reserve account list

A list of Stellar testnet account identifiers whose balances form the reserve
total. The host reads these balances live at the recorded ledger sequence.

### 5.3 Public outputs

Emitted by the guest and consumed by the contract: commitment root, solvency
result, timestamp, reserve ledger sequence, and, when configured, `L` and `R`.

### 5.4 Inclusion path

For a customer leaf: the leaf contents and the sibling hashes and subtree sums
along the path to the root, sufficient for the contract to recompute the root.

## 6. End-to-end operation

1. The operator prepares the customer ledger and the reserve account list.
2. The host reads live reserve balances at a fixed ledger sequence.
3. The host runs the guest, which builds the commitment, enforces the
   constraints, and proves coverage. It emits a receipt and public outputs.
4. The host submits the receipt and public outputs to the contract.
5. The contract verifies the receipt and writes the attestation.
6. An auditor reads the latest attestation.
7. A customer fetches their inclusion path and the contract confirms inclusion
   against the attestation root.

## 7. Verification by third parties

- **Auditor.** Reads the latest attestation and confirms the result is current
  and the receipt verified.
- **Customer.** Confirms inclusion of their own balance through the contract.
- **Anyone.** Re-reads the reserve accounts at the recorded ledger sequence to
  confirm the reserve side was backed by real on-chain balances.

## 8. Security notes

- Removing or weakening the non-negative leaf constraint reintroduces the
  under-reporting attack. The constraint is mandatory.
- A hash parameter mismatch between guest and contract breaks inclusion checks
  silently; the shared test vector check guards against this.
- The reserve figure is only as meaningful as the recorded ledger sequence; the
  attestation must carry it so the reserve read is reproducible.

## 9. Interface

A **Next.js (App Router) / React** app with two surfaces, both driven by real
responses:

- **Attestation view.** Shows the latest attestation's status, timestamp, root,
  prover account, and reserve ledger sequence. Loading, empty, and error states
  reflect real contract and network responses. Reads either directly from the
  contract via Stellar RPC or from the Neon attestation-history index, which
  mirrors real on-chain data.
- **Inclusion check.** A customer enters their identifier and balance; a Next.js
  route handler assembles their Merkle path from the committed ledger stored in
  Neon; the contract's `check_inclusion` returns the result, displayed as
  returned.

The interface uses solid colors only and contains no gradients, mock data,
placeholder text, or TODO markers.

### 9.1 Web app and database (Neon)

- **Framework.** Next.js (App Router) + React. UI plus server-side route
  handlers.
- **Database.** Neon serverless Postgres. Tables:
  - `attestations` — `result`, `timestamp`, `root`, `prover`, `reserve_sequence`.
    A mirror of on-chain records, written by the indexer.
  - `ledger_entries` — `customer_id`, `balance`. The generated customer ledger.
  - `merkle_nodes` — `level`, `index`, `hash`, `subtree_sum`. The Poseidon2
    Merkle-sum tree nodes, used to assemble inclusion paths.
- **Indexer.** Mirrors each on-chain attestation into `attestations` so the view
  can read history without re-scanning. The mirror reflects real chain state
  only.
- **Honesty.** Neon stores only generated data (the ledger, documented as
  generated) and derivations of real artifacts (the attestation mirror, the
  Merkle nodes). It is never a source of fabricated values, and the contract
  remains the source of truth for the attestation and the inclusion result.

## 10. Limitations and follow-ups

- A single proving run bounds the ledger size; recursive proving would lift this.
- A Circom plus Groth16 variant would lower on-chain verification cost at the
  expense of more circuit engineering.
- Scheduled re-attestation with a browsable history would match how production
  proof of reserves runs over time.
