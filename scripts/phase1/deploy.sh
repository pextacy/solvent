#!/usr/bin/env bash
# Deploy (or redeploy) solvent-contract to Stellar testnet.
#
# Testnet state can be reset, which wipes the deployed contract; this script
# rebuilds the Wasm and redeploys it, passing the constructor args that PIN the
# administrator, the RISC Zero verifier, and the guest image id. Pinning is what
# keeps a forged or permissive verifier off the proof's critical path, so the
# constructor args are mandatory — a deploy without them is wrong.
#
# It then rewrites `APP_ID` in scripts/deployments.env so the other scripts
# (phase1 verify, phase3 submit) and the web app pick up the new id.
#
# This is the single source of truth for deploying the contract; phase3's
# DEPLOY=1 path calls it rather than duplicating the deploy.
#
# Env (sourced from scripts/deployments.env, overridable):
#   STELLAR_SOURCE    signing identity (funded via friendbot)   (default: solvent)
#   STELLAR_NETWORK   network passphrase alias                  (default: testnet)
#   VERIFIER_ID       the RISC Zero verifier to pin             (required)
#   ADMIN             admin address to pin     (default: address of STELLAR_SOURCE)
#
# Note: the RISC Zero verifier itself is a separate, external contract. If a reset
# also wiped it, rebuild + deploy it from github.com/NethermindEth/stellar-risc0-verifier,
# set VERIFIER_ID in scripts/deployments.env, then run this.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"
# NOTE: scripts/deployments.env is gitignored (it is rewritten in place below and
# is the most likely future secret-leak vector). The tracked template is
# scripts/deployments.env.example — copy it to scripts/deployments.env on a fresh
# checkout. We source/rewrite the live on-disk file, never the .example.
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

: "${VERIFIER_ID:?set VERIFIER_ID in scripts/deployments.env (the RISC Zero verifier to pin)}"
STELLAR_SOURCE="${STELLAR_SOURCE:-solvent}"
STELLAR_NETWORK="${STELLAR_NETWORK:-testnet}"

echo "== build solvent-contract (wasm32v1-none) + host (for image-id) =="
(cd contract && cargo build --target wasm32v1-none --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)
WASM="$root/contract/target/wasm32v1-none/release/solvent_contract.wasm"

# The contract pins admin + verifier + guest image id at construction, so a
# submitter can never swap in a permissive verifier or a foreign program.
ADMIN="${ADMIN:-$(stellar keys address "$STELLAR_SOURCE")}"
IMAGE_ID="$(host/target/release/solvent image-id)"
echo "== deploy: constructor admin=$ADMIN verifier=$VERIFIER_ID image_id=$IMAGE_ID =="
NEW_APP="$(stellar contract deploy \
  --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" \
  --wasm "$WASM" \
  -- --admin "$ADMIN" --verifier "$VERIFIER_ID" --image_id "$IMAGE_ID")"
echo "deployed solvent-contract: $NEW_APP"

# Persist the new id back into deployments.env (the one source the other scripts
# and the web app read).
envf="$root/scripts/deployments.env"
if grep -q '^APP_ID=' "$envf"; then
  # Portable in-place edit: BSD/macOS sed wants `-i ''` while GNU sed wants `-i`,
  # so rewrite via a temp file instead and avoid the incompatibility entirely.
  tmp="$(mktemp)"
  sed "s|^APP_ID=.*|APP_ID=$NEW_APP|" "$envf" > "$tmp" && mv "$tmp" "$envf"
else
  echo "APP_ID=$NEW_APP" >> "$envf"
fi
echo "== updated APP_ID in scripts/deployments.env =="
echo "The web app does not read a contract id directly — it talks only to the backend"
echo "(SOLVENT_BACKEND_URL + SOLVENT_CUSTODIAN_SLUG). Register this contract id on the"
echo "backend custodian (contract_id=$NEW_APP) via the admin API / operator console."
