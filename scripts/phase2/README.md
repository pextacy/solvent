# Phase 2 — solvency guest program (zero-knowledge core)

The guest builds a Poseidon2 Merkle-sum tree over the customer ledger, enforces
non-negative leaves, computes liability `L`, proves the authenticated reserve
total `R` covers `L`, and commits a canonical 45-byte journal (root ‖ solvent ‖
timestamp ‖ reserve_sequence). `L` and `R` stay private.

## Pieces

- `crypto/` — no_std Poseidon2 (faithful port of the `zkhash` BN254 reference,
  cross-checked byte-for-byte) + the Merkle-sum tree + shared IO types.
- `guest/methods/guest/` — the guest program (compiles to riscv32im).
- `host/` — `solvent exec|prove`: assemble input, run the executor or the real
  prover, decode/verify the journal.
- `ledger/` — deterministic generated ledger.

## Run (fast checks — execution + negative-leaf defense)

```
bash scripts/phase2/run_phase2.sh
```

This builds everything, executes the guest over a 100-account ledger (cross-
checking the committed root against a host recomputation), and confirms an
injected negative leaf is **rejected** (the guest panics → no proof possible).

## Real STARK proof (deferred — CPU-heavy)

Proving is expensive on CPU (~14.6M cycles for 8 accounts; ~210M for 100). The
real proof is opt-in and intended for the final test pass:

```
RUN_PROVE=1 PROVE_COUNT=8 bash scripts/phase2/run_phase2.sh
```

## Validated by execution (measured 2026-06-22)

- 100 accounts execute in ~1.9s, 210M cycles; host root == guest committed root.
- Negative leaf → guest panics `negative leaf balance`; no receipt can be made.
- Poseidon2 port reproduces `zkhash` byte-for-byte (`cargo test -p solvent-crypto`).
