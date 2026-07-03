#!/usr/bin/env bash
# Reprove submit — the COMBINED-correct invocation that phase3 (synthetic
# reserves) and phase6 (hardcoded 2023 timestamp) each get half-right:
#   - LIVE reserves bound from Stellar (--reserves), and
#   - a REAL current timestamp (--ts now).
#
# Targets the freshly-redeployed contract (APP_ID in deployments.env, pinned to
# the new-crypto guest image id). Real STARK + Groth16 proof, submitted on-chain.
# Heavy: needs Docker running for the Groth16 wrap; ~1-3h on an M3.
set -euo pipefail
export RISC0_DEV_MODE=0

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

# The proven ledger MUST be byte-identical to the backend's committed ledger so
# the on-chain root matches what the backend re-commits. Both are gen-ledger
# --count 8 --seed 1 (verified equal).
data="$root/ledger/data"
mkdir -p "$data"
ledger/target/release/gen-ledger --count 8 --seed 1 > "$data/reprove_ledger.csv"

PROVER="$(stellar keys address "$STELLAR_SOURCE")"
export APP_ID VERIFIER_ID STELLAR_SOURCE STELLAR_NETWORK PROVER

# Reserve-account list to bind, overridable so a mainnet run (see
# scripts/mainnet/deploy.sh) can point at its own accounts. Matches phase6's
# RESERVES_FILE contract; defaults to the testnet list.
RESERVES_FILE="${RESERVES_FILE:-$root/ledger/reserves.txt}"

echo "== reprove submit =="
echo "  contract (APP_ID) = $APP_ID"
echo "  verifier          = $VERIFIER_ID"
echo "  prover            = $PROVER"
echo "  ledger            = $data/reprove_ledger.csv (8 accounts, seed 1)"
echo "  reserves          = $RESERVES_FILE (live read)"
echo "  ts                = $(date +%s) ($(date))"
echo

host/target/release/solvent submit \
  --ledger "$data/reprove_ledger.csv" \
  --reserves "$RESERVES_FILE" \
  --ts "$(date +%s)"

echo
echo "== submit complete; confirm via latest() =="
stellar contract invoke --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" --id "$APP_ID" -- latest 2>&1 | tail -3
