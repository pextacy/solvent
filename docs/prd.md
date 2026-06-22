# PRD — Solvent

Zero-knowledge proof of solvency for asset issuers and anchors on Stellar.

## 1. Summary

Solvent lets a custodian (a Stellar anchor, a stablecoin issuer, or an
exchange) prove on-chain that its reserves cover its customer liabilities,
without revealing individual customer balances and without revealing the total
liability or total reserve figure unless it chooses to.

The proof is generated off-chain with a RISC Zero zkVM program and verified by a
Soroban smart contract on Stellar. A successful verification writes a signed
solvency attestation to the ledger. Any customer can independently confirm that
their own balance was included in the proven liability set.

## 2. Problem

After several custodian failures, proof of reserves became standard practice.
The methods in common use have two structural weaknesses:

1. **Liability under-reporting.** A Merkle-sum tree of customer balances can be
   gamed by inserting negative-balance leaves, which shrinks the reported total
   liability below the true figure. Plain Merkle-sum schemes do not constrain
   leaf signs.
2. **Privacy leakage.** Publishing a Merkle-sum tree lets an observer infer
   neighbouring customers' balances from sibling sums, and forces the custodian
   to disclose its total book size.

A custodian therefore faces a real tension: it must convince an auditor or
regulator that it is solvent, while refusing to expose its balance sheet to
competitors or its customers to each other. Zero-knowledge proof is the only
mechanism that resolves both sides of that tension at once.

## 3. Goals

- Prove `total_reserves >= total_liabilities` without disclosing per-customer
  balances.
- Enforce that every customer balance is non-negative, closing the
  under-reporting hole.
- Let each customer verify inclusion of their own balance in the proven set.
- Anchor the result on Stellar as a timestamped, queryable attestation.
- Use Stellar's native cryptographic host functions (Poseidon2, BN254) so the
  on-chain cost is realistic for repeated, scheduled attestations.

## 4. Non-goals

- Custody, key management, or movement of customer funds.
- Identity or KYC of customers.
- Cross-chain reserve aggregation.
- A production admin console. The interface ships only the two surfaces needed
  to demonstrate the system: the public attestation view and the customer
  inclusion check.

## 5. Users

- **Custodian operator.** Runs the prover over the customer ledger and the
  reserve account set, then submits the proof to the contract.
- **Auditor / regulator.** Reads the on-chain attestation and confirms it is
  current and valid.
- **Customer.** Confirms their balance was counted in the liability total.

## 6. User stories

1. As a custodian operator, I can run a single command over my customer ledger
   and reserve account list and obtain a proof and its public outputs.
2. As a custodian operator, I can submit that proof to the Soroban contract and
   see a solvency attestation written to the ledger.
3. As an auditor, I can query the contract and read the latest attestation: its
   timestamp, the liability commitment root, and the solvency result.
4. As a customer, I can enter my account identifier and balance, fetch my
   inclusion path, and have the contract confirm my leaf is under the published
   root.
5. As any party, I can confirm that the reserve side of the proof references
   real Stellar account balances rather than asserted figures.

## 7. Functional requirements

### 7.1 Prover
- Reads a customer ledger (account identifier, balance) and a reserve account
  list (Stellar account IDs).
- Builds a Poseidon2 Merkle-sum tree over the customer ledger.
- Constrains every leaf balance to be non-negative.
- Computes total liability `L` as the tree's root sum.
- Computes total reserve `R` from the on-chain balances of the reserve
  accounts, passed in as authenticated inputs.
- Proves `R >= L`.
- Emits public outputs: the Merkle root, the solvency result, and the
  attestation timestamp. `R` and `L` are private by default and can be exposed
  individually by configuration.

### 7.2 Soroban verifier contract
- Accepts a RISC Zero receipt and its public outputs.
- Verifies the receipt through the RISC Zero Stellar verifier.
- On success, stores an attestation record: timestamp, Merkle root, solvency
  result, and the prover account.
- Exposes a read function returning the latest attestation.
- Exposes an inclusion-check function: given a customer leaf and its Merkle
  path, recomputes the path with the native Poseidon2 host function and confirms
  it resolves to the stored root.

### 7.3 Reserve binding
- Reserve accounts are real Stellar testnet accounts. Their balances are read
  from the network at proving time and bound into the proof so the reserve
  figure cannot be asserted without backing.

### 7.4 Interface
A **Next.js (App Router) / React** app backed by **Neon** (serverless Postgres).

- **Attestation view.** Shows the latest on-chain attestation: status,
  timestamp, root, prover account, and reserve ledger sequence. States for
  loading, empty (no attestation yet), and error are all rendered explicitly with
  real contract responses. Reads from the contract via Stellar RPC or from the
  Neon attestation-history index, which mirrors real on-chain data.
- **Inclusion check.** A customer enters their identifier and balance; a Next.js
  route handler assembles their Merkle path from the committed ledger stored in
  Neon; the contract confirms inclusion. The result shown is the contract's
  actual return value.

### 7.5 Web app and database
- **Frontend:** Next.js (App Router) + React.
- **Database:** Neon serverless Postgres, holding `attestations` (mirror of
  on-chain records), `ledger_entries` (generated customer ledger), and
  `merkle_nodes` (Poseidon2 Merkle-sum tree nodes for inclusion paths).
- **Indexer:** mirrors each on-chain attestation into Neon. Neon holds only
  generated data and derivations of real artifacts; the contract is the source of
  truth.

## 8. Non-functional requirements

- **Frontend.** Next.js (App Router) + React for the web app.
- **Database.** Neon serverless Postgres for the attestation index, the generated
  ledger, and the Merkle nodes used to serve inclusion paths. Neon stores only
  generated data and derivations of real on-chain artifacts.
- **Network.** Stellar testnet for all on-chain operations.
- **Determinism.** The same ledger and reserve set always produce the same root
  and result.
- **Cost.** On-chain verification and inclusion checks use native host functions
  to keep per-attestation cost low enough to run on a schedule.
- **Honesty.** The README states exactly which inputs are real (reserve
  balances, contract, proofs, inclusion checks) and which are generated (the
  customer ledger), with the generation method described.

## 9. Interface constraints

- Solid colors only. No gradients.
- No mock data, no placeholder text, no TODO markers in shipped surfaces. Every
  value displayed comes from a real contract call, network read, or proof
  output. Empty and error states are real states, not filler.

## 10. Success criteria

- A proof generated over a customer ledger verifies in the Soroban contract on
  testnet and writes an attestation.
- The reserve figure in the proof is bound to real testnet account balances.
- A customer inclusion check returns true for an included leaf and false for an
  excluded one, verified on-chain.
- A negative-balance leaf injected into the ledger causes proof generation to
  fail, demonstrating the under-reporting defense.
- The full flow is shown end to end in a two-to-three minute recording.

## 11. Out-of-scope follow-ups

- Recursive proofs to scale beyond a single proving run.
- A Circom + Groth16 prover variant for cheaper verification.
- Scheduled, automated re-attestation with historical attestation browsing.
