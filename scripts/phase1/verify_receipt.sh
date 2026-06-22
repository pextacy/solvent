#!/usr/bin/env bash
# Phase 1 — prove the receipt-to-contract integration on Stellar testnet.
#
# Runs a known-good RISC Zero Groth16 receipt through both:
#   1. the verifier contract directly, and
#   2. solvent-contract.verify_receipt, which cross-contract-calls the verifier,
# then runs a tampered-journal negative case that must be rejected.
#
# The known-good vector (seal/image_id/journal) is the verifier repo's own
# passing test vector; see scripts/phase1/README.md. journal is the SHA-256
# digest of the guest journal bytes (0x01000078).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
# shellcheck disable=SC1091
source "$root/scripts/deployments.env"

SEAL="$(cat "$here/seal.hex")"
IMAGE_ID="$(cat "$here/image_id.hex")"
JDIG="$(cat "$here/journal_digest.hex")"
BADJDIG="${JDIG%??}$(printf '%02x' $(( 0x${JDIG: -2} ^ 1 )))"

inv() { stellar contract invoke --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" "$@"; }

echo "== 1. verifier.verify (known-good) — expect: null (Ok) =="
inv --id "$VERIFIER_ID" --send=yes -- \
  verify --seal "$SEAL" --image_id "$IMAGE_ID" --journal "$JDIG"

echo "== 2. solvent-contract.verify_receipt cross-call (known-good) — expect: success =="
inv --id "$APP_ID" --send=yes -- \
  verify_receipt --verifier "$VERIFIER_ID" --seal "$SEAL" --image_id "$IMAGE_ID" --journal "$JDIG"

echo "== 3. NEGATIVE: tampered journal — expect: Contract error #0 (InvalidProof) =="
if inv --id "$APP_ID" -- \
  verify_receipt --verifier "$VERIFIER_ID" --seal "$SEAL" --image_id "$IMAGE_ID" --journal "$BADJDIG"; then
  echo "FAIL: tampered receipt was accepted" >&2
  exit 1
else
  echo "OK: tampered receipt rejected as expected"
fi
