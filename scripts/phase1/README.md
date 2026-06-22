# Phase 1 — on-chain verification path

This retires the highest-risk integration first: a RISC Zero receipt verified by a
Soroban contract on Stellar testnet.

## What is here

- `seal.hex`, `image_id.hex`, `journal_digest.hex` — a **known-good** RISC Zero
  Groth16 receipt. Source: the Nethermind verifier's own passing test vector
  (`contracts/groth16-verifier/src/test.rs` in
  github.com/NethermindEth/stellar-risc0-verifier). The seal is 260 bytes and
  begins with the 4-byte selector `73c457ba`. `journal_digest` is
  `sha256(0x01000078)` — `verify` takes the journal digest, not the raw journal.
- `verify_receipt.sh` — runs the positive and negative cases on testnet.

## Deployed (testnet, 2026-06-21)

- Verifier (Nethermind Groth16, selector `73c457ba`, version 3.0.0):
  `CDUKKEFHXSERU4BKO73EIG4FA7OUVD3NGD7K2XEQZ2775NH2BQF3CEEE`
- Solvent contract: `CBVEVHA6QLAKMRAXWBLWZAXC63375OAO5UHHXZKQS7S3UHC3FSZJCL7J`

The blog-referenced router `CBY3...` no longer exists — testnet was reset — so we
built and deployed the verifier ourselves from the Nethermind repo.

## Result (measured)

- `verifier.verify(known-good)` → `null` (Ok) on testnet.
- `solvent-contract.verify_receipt(known-good)` → cross-contract call to the
  verifier returns successfully.
- Tampered journal → `Error(Contract, #0)` = `InvalidProof`; the cross-call traps
  and `solvent-contract` escalates it to a VM trap. Verification discriminates.

## Re-run

```
bash scripts/phase1/verify_receipt.sh
```

If testnet has been reset, redeploy first (see the host/contract build commands in
the repo README), update `scripts/deployments.env`, then re-run.
