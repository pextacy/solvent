# Ledger

## Customer ledger (generated)

The customer ledger is **generated**, not drawn from real customers. It exists to
exercise the prover and the inclusion check end to end; it is not real customer
data and is never presented as such.

Generation is deterministic:

```
cargo run --release -- --count 100 --seed 1 > customers.csv
```

- A SplitMix64 PRNG seeded by `--seed` produces each balance in `[0, 1_000_000]`.
- `--count` rows are emitted; the customer id is the row index (`cust-00000000`).
- All balances are non-negative. The non-negative leaf constraint is enforced
  again, independently, inside the guest — that is the load-bearing check.
- The same `--seed` and `--count` always produce the same ledger, and therefore
  the same commitment root.

## Reserve account list (real)

The reserve account list is a set of **real** Stellar testnet account
identifiers whose live balances form the reserve total `R`. The host reads these
balances from the network at a fixed ledger sequence and binds them into the
proof (Phase 4). The reserve side is real, not generated.

Format: one Stellar account id (`G...`) per line in `reserves.txt` (`#`
comments allowed). Populated in Phase 4 with three real testnet accounts,
friendbot-funded. The host reads their live native balances from Horizon at the
latest ledger sequence (`solvent reserves --reserves ledger/reserves.txt`) and
binds the sum `R` and that sequence into the proof — never an asserted figure.
