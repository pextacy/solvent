#!/usr/bin/env bash
# Phase 4 — reserve binding to live Stellar testnet balances.
#
# Phase 4's load-bearing claim: the reserve total R is read LIVE from real
# testnet accounts at a fixed ledger sequence and bound into the proof — never an
# asserted number. This script reproduces that binding without the heavy proof:
#
#   1. `solvent reserves` reads each reserve account's native balance from Horizon
#      at the latest ledger sequence and sums them into R (integer stroops, no
#      floating point). The sequence is recorded so anyone can re-read the same
#      accounts and reproduce R.
#   2. `solvent exec --reserves` feeds that live R and the ledger sequence into the
#      guest as authenticated inputs, executes the guest over a generated customer
#      ledger, and confirms:
#        - the host-recomputed root matches the guest's committed root (L private),
#        - R >= L holds with the live R (coverage),
#        - reserve_sequence is committed in the journal (so the attestation carries
#          the read point).
#
# What it deliberately does NOT do: produce a real STARK/Groth16 proof or write the
# attestation on-chain (the project-wide deferred heavy step) — that is Phase 3's
# `solvent submit` with `--reserves ledger/reserves.txt`.
#
# Requires network access to Horizon testnet (https://horizon-testnet.stellar.org)
# and the reserve accounts in ledger/reserves.txt to be funded.
#
# Env:
#   COUNT   customer count for the generated ledger (default 100)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

COUNT="${COUNT:-100}"
RESERVES_FILE="${RESERVES_FILE:-ledger/reserves.txt}"
BIN=host/target/release/solvent
data=ledger/data
mkdir -p "$data"

echo "== build host + ledger generator =="
(cd ledger && cargo build --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)

echo "== live reserve read: sum real testnet balances at the latest ledger seq =="
# The reserve side is REAL: live native balances of the accounts in $RESERVES_FILE.
$BIN reserves --reserves "$RESERVES_FILE"

echo "== generate $COUNT-account ledger =="
ledger/target/release/gen-ledger --count "$COUNT" --seed 1 > "$data/ledger.csv"

echo "== bind the live R into the proof: exec the guest with --reserves =="
# --reserves overrides any margin: R and the ledger sequence come from the live
# read above, are fed to the guest as authenticated inputs, and the guest commits
# reserve_sequence in the journal. The line below must report:
#   host root matches guest: true   (and the journal's solvent flag is true)
$BIN exec --ledger "$data/ledger.csv" --reserves "$RESERVES_FILE" --ts 1700000000

echo
echo "== Phase 4 checks passed =="
echo "R is bound to LIVE testnet balances at a recorded ledger sequence (never"
echo "asserted); the host root matches the guest's committed root and R >= L holds."
echo "To write the attestation on-chain over these live reserves, run:"
echo "  APP_ID=\$APP_ID STELLAR_SOURCE=\$STELLAR_SOURCE PROVER=\$PROVER \\"
echo "    $BIN submit --ledger $data/ledger.csv --reserves $RESERVES_FILE"
