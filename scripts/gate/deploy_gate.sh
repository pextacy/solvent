#!/usr/bin/env bash
# Deploy the Solvent issuer gate (the RWA/stablecoin demo token) and pin it to the
# deployed Solvent verifier contract. The gate only lets `mint` create units while
# Solvent's latest attestation proves solvency (R >= L) AND is fresh — putting the
# proof on the critical path of value creation. Beyond mint it is a real (minimal)
# token: balances, transfer, and burn.
#
# Works against whatever network scripts/deployments.env selects (testnet or
# mainnet) — the gate reads the SAME APP_ID the rest of the project uses.
#
# Env (sourced from scripts/deployments.env, overridable):
#   STELLAR_SOURCE   signing identity                         (default: solvent)
#   STELLAR_NETWORK  network alias                            (default: testnet)
#   APP_ID           the Solvent verifier contract to gate on (required)
#   GATE_ISSUER      address authorized to mint               (default: STELLAR_SOURCE's address)
#   GATE_MAX_AGE     freshness window in seconds, 0 = off     (default: 3600)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root"
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

: "${APP_ID:?set APP_ID in scripts/deployments.env (the deployed Solvent verifier contract)}"
STELLAR_SOURCE="${STELLAR_SOURCE:-solvent}"
STELLAR_NETWORK="${STELLAR_NETWORK:-testnet}"
GATE_MAX_AGE="${GATE_MAX_AGE:-3600}"
# The issuer authorized to mint. Defaults to the signing identity's own address,
# so the deployer is the issuer unless GATE_ISSUER is set explicitly.
GATE_ISSUER="${GATE_ISSUER:-$(stellar keys address "$STELLAR_SOURCE")}"

echo "== build solvent-gate (wasm32v1-none) =="
(cd gate && cargo build --target wasm32v1-none --release -q)
WASM="$root/gate/target/wasm32v1-none/release/solvent_gate.wasm"

echo "== deploy gate: solvent=$APP_ID issuer=$GATE_ISSUER max_age=${GATE_MAX_AGE}s (network=$STELLAR_NETWORK) =="
GATE_ID="$(stellar contract deploy \
  --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" \
  --wasm "$WASM" \
  -- --solvent "$APP_ID" --issuer "$GATE_ISSUER" --max_age "$GATE_MAX_AGE")"
echo "deployed solvent-gate: $GATE_ID"

# Persist GATE_ID back into deployments.env so the web /issuer page and any demo
# can read it.
envf="$root/scripts/deployments.env"
if grep -q '^GATE_ID=' "$envf"; then
  tmp="$(mktemp)"
  sed "s|^GATE_ID=.*|GATE_ID=$GATE_ID|" "$envf" > "$tmp" && mv "$tmp" "$envf"
else
  echo "GATE_ID=$GATE_ID" >> "$envf"
fi
echo "== updated GATE_ID in scripts/deployments.env =="
echo
echo "Try it (mint needs the issuer's signature AND a fresh, solvent attestation;"
echo " --source-account below signs as the issuer when GATE_ISSUER is its address):"
echo "  stellar contract invoke --network $STELLAR_NETWORK --source-account $STELLAR_SOURCE \\"
echo "    --id $GATE_ID -- mint --to \$(stellar keys address $STELLAR_SOURCE) --amount 1000"
echo "  # then: -- balance --addr <G...> | transfer --from <G> --to <G> --amount N | burn --from <G> --amount N"
