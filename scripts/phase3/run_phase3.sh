#!/usr/bin/env bash
# Phase 3 — verifier contract & attestation storage.
#
# End-to-end on testnet:
#   1. (optional) build + redeploy solvent-contract  [DEPLOY=1]
#   2. generate a small customer ledger
#   3. host `submit`: prove the guest to Groth16, hand the receipt + public
#      outputs to the contract's `submit`, which verifies on-chain and stores the
#      attestation, then confirm it via `latest()`.
#
# The Groth16 wrap needs Docker running (risc0 STARK->Groth16). Proving is
# CPU-heavy, so this defaults to a small ledger.
#
# Env:
#   DEPLOY       set to 1 to rebuild + redeploy the contract first (default 0)
#   PROVE_COUNT  customer count for the proof                      (default 8)
#   SEQ          reserve ledger sequence recorded in the attestation (default 12345)
#   TS           attestation timestamp                            (default: now)
set -euo pipefail
export RISC0_DEV_MODE=0

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

PROVE_COUNT="${PROVE_COUNT:-8}"
SEQ="${SEQ:-12345}"
TS="${TS:-$(date +%s)}"
data=ledger/data
mkdir -p "$data"

echo "== preflight: Docker must be running for the Groth16 wrap =="
docker ps >/dev/null 2>&1 || { echo "Docker daemon not reachable; start Docker Desktop" >&2; exit 1; }

echo "== build host + ledger generator =="
(cd ledger && cargo build --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)

if [ "${DEPLOY:-0}" = "1" ]; then
  # Single source of truth for the deploy (pins admin + verifier + image id);
  # it rewrites APP_ID in deployments.env, which we then re-source.
  bash "$root/scripts/phase1/deploy.sh"
  # shellcheck disable=SC1091
  source "$root/scripts/lib/deployments_env.sh"
fi

echo "== generate $PROVE_COUNT-account ledger =="
ledger/target/release/gen-ledger --count "$PROVE_COUNT" --seed 1 > "$data/ledger_phase3.csv"

# The prover account is the submitter; it authorizes `submit` and is recorded
# as the attestation's `prover`.
PROVER="$(stellar keys address "$STELLAR_SOURCE")"
echo "prover account: $PROVER"

echo "== submit (prove -> Groth16 -> on-chain submit -> latest) =="
export APP_ID VERIFIER_ID STELLAR_SOURCE STELLAR_NETWORK PROVER
host/target/release/solvent submit \
  --ledger "$data/ledger_phase3.csv" \
  --margin 1000 --seq "$SEQ" --ts "$TS"

echo "== Phase 3 complete: attestation written and confirmed via latest() =="
