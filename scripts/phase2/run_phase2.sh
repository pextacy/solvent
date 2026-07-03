#!/usr/bin/env bash
# Phase 2 — the solvency guest program (zero-knowledge core).
#
# 1. Generates a customer ledger (default 100 accounts).
# 2. Executes the guest over it (fast, no proof) and cross-checks the committed
#    root against a host-side recomputation.
# 3. Injects a negative-balance leaf and confirms the guest REJECTS it (the
#    under-reporting defense).
# 4. Produces a real STARK proof over a (configurable) ledger and verifies it.
#
# Env:
#   COUNT       customer count for exec               (default 100)
#   RUN_PROVE   set to 1 to run the real STARK proof   (default 0 — deferred;
#               proving is CPU-heavy: ~hours for 100 accounts on a dev CPU)
#   PROVE_COUNT customer count for the real proof      (default 8)
set -euo pipefail
export RISC0_DEV_MODE=0

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
COUNT="${COUNT:-100}"
PROVE_COUNT="${PROVE_COUNT:-8}"
BIN=host/target/release/solvent
data=ledger/data
mkdir -p "$data"

echo "== build =="
(cd ledger && cargo build --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)

echo "== generate ledgers =="
ledger/target/release/gen-ledger --count "$COUNT" --seed 1 > "$data/ledger.csv"
ledger/target/release/gen-ledger --count "$PROVE_COUNT" --seed 1 > "$data/ledger_prove.csv"
# Negative variant: flip row 4's balance (data row 4 -> file line 5) negative.
# Rewrite the balance field in place and re-emit the WHOLE record (OFS=FS=,), so
# a future CSV column addition can't silently drop data. Same snippet as phase6.
awk 'BEGIN{FS=OFS=","} NR==5{$2=-500000} {print}' "$data/ledger.csv" > "$data/ledger_neg.csv"

echo "== exec $COUNT accounts =="
$BIN exec --ledger "$data/ledger.csv" --margin 1000 --seq 12345 --ts 1700000000

echo "== NEGATIVE leaf must be rejected =="
# A negative leaf makes the guest panic, so exec exits non-zero. That failure
# IS the under-reporting defense.
if $BIN exec --ledger "$data/ledger_neg.csv" --margin 100000000 >/dev/null 2>&1; then
  echo "FAIL: negative leaf was accepted" >&2; exit 1
else
  echo "OK: guest rejected the negative leaf (exec failed as expected)"
fi

if [ "${RUN_PROVE:-0}" = "1" ]; then
  echo "== prove $PROVE_COUNT accounts (real STARK) =="
  $BIN prove --ledger "$data/ledger_prove.csv" --margin 1000 --seq 12345 --ts 1700000000
else
  echo "== real STARK proof DEFERRED (set RUN_PROVE=1 to run; CPU-heavy) =="
fi

echo "== Phase 2 checks passed =="
