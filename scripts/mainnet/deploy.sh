#!/usr/bin/env bash
# Deploy Solvent to Stellar MAINNET (Public Global Stellar Network).
#
# This is the SAME contract and constructor pins as testnet (admin + RISC Zero
# verifier + guest image id); only the network and the funding/verifier differ.
# It deliberately reads a SEPARATE env file (scripts/deployments.mainnet.env) so
# mainnet credentials never mix with the testnet ones, and it refuses to run with
# unedited placeholders.
#
# ── One-time external prerequisites (only YOU can do these) ──────────────────
#   1. A funded MAINNET account. Create a key and fund it with real XLM:
#        stellar keys generate solvent-mainnet
#        stellar keys address  solvent-mainnet      # send XLM here, then verify
#   2. The RISC Zero Groth16 verifier deployed on MAINNET. Either find the
#      canonical Nethermind deployment for the current network protocol, or deploy
#      it yourself from github.com/NethermindEth/stellar-risc0-verifier. Put its
#      contract id in VERIFIER_ID below.
#   3. Confirm mainnet has the protocol that supports on-chain Groth16/bn254
#      verification (Protocol 25 "X-Ray"). If it is not yet on mainnet, this deploy
#      will succeed but `submit` will fail until the verifier path is live.
#
# Copy scripts/deployments.mainnet.env.example -> scripts/deployments.mainnet.env,
# fill it in, then run this script.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"

envf="$root/scripts/deployments.mainnet.env"
if [[ ! -f "$envf" ]]; then
  echo "missing $envf — copy scripts/deployments.mainnet.env.example and fill it in." >&2
  exit 1
fi
# shellcheck disable=SC1090,SC1091  # sourced path is a runtime variable
source "$envf"

STELLAR_SOURCE="${STELLAR_SOURCE:-solvent-mainnet}"
STELLAR_NETWORK="${STELLAR_NETWORK:-mainnet}"

# Refuse to run against placeholders — a real mainnet deploy must have real values.
: "${VERIFIER_ID:?set VERIFIER_ID in $envf (the MAINNET RISC Zero verifier contract id)}"
if [[ "$VERIFIER_ID" == C* && ${#VERIFIER_ID} -eq 56 ]]; then :; else
  echo "VERIFIER_ID does not look like a Stellar contract id (C..., 56 chars): $VERIFIER_ID" >&2
  exit 1
fi
case "$VERIFIER_ID" in *CHANGE*|*PLACEHOLDER*|*XXXX*) echo "VERIFIER_ID is still a placeholder." >&2; exit 1;; esac

# Confirm the signing account exists and resolve its address (fails loudly if the
# key is not configured / the account is unfunded for fees).
ADMIN="${ADMIN:-$(stellar keys address "$STELLAR_SOURCE")}"
echo "== MAINNET deploy =="
echo "   network  = $STELLAR_NETWORK"
echo "   source   = $STELLAR_SOURCE ($ADMIN)"
echo "   verifier = $VERIFIER_ID"
read -r -p "This spends real XLM on Stellar mainnet. Type 'mainnet' to proceed: " confirm
[[ "$confirm" == "mainnet" ]] || { echo "aborted."; exit 1; }

echo "== build contract (wasm32v1-none) + host (for image-id) =="
(cd contract && cargo build --target wasm32v1-none --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)
WASM="$root/contract/target/wasm32v1-none/release/solvent_contract.wasm"
IMAGE_ID="$(host/target/release/solvent image-id)"

echo "== deploy: constructor admin=$ADMIN verifier=$VERIFIER_ID image_id=$IMAGE_ID =="
NEW_APP="$(stellar contract deploy \
  --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" \
  --wasm "$WASM" \
  -- --admin "$ADMIN" --verifier "$VERIFIER_ID" --image_id "$IMAGE_ID")"
echo "deployed solvent-contract (mainnet): $NEW_APP"

# Persist APP_ID into the mainnet env only.
if grep -q '^APP_ID=' "$envf"; then
  tmp="$(mktemp)"; sed "s|^APP_ID=.*|APP_ID=$NEW_APP|" "$envf" > "$tmp" && mv "$tmp" "$envf"
else
  echo "APP_ID=$NEW_APP" >> "$envf"
fi
echo "== updated APP_ID in $envf =="
echo
echo "Next:"
echo "  • Register this contract on the backend custodian (contract_id=$NEW_APP, network=mainnet)."
echo "  • Deploy the gate against it:  STELLAR_NETWORK=$STELLAR_NETWORK APP_ID=$NEW_APP scripts/gate/deploy_gate.sh"
echo "  • Produce a real mainnet attestation with scripts/reprove_submit.sh (env pointed at mainnet)."
