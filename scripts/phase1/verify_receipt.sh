#!/usr/bin/env bash
# Phase 1 — prove the RISC Zero receipt-to-contract integration on Stellar testnet.
#
# Runs a known-good RISC Zero Groth16 receipt through the on-chain verifier
# contract's `verify`, then a tampered-journal negative case that must be rejected.
#
# NOTE: the Solvent contract no longer exposes a standalone `verify_receipt`
# wrapper — proof verification now happens INSIDE `submit` (the verifier is
# cross-called there before an attestation is written). So this script exercises
# the verifier directly, which is the integration Phase 1 set out to demonstrate:
# that our pinned seal/image_id/journal vector verifies on-chain and a tampered
# journal does not.
#
# The known-good vector (seal/image_id/journal) is the verifier repo's own passing
# test vector; see scripts/phase1/README.md. journal is the SHA-256 digest of the
# guest journal bytes (0x01000078).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
# shellcheck disable=SC1091
source "$root/scripts/lib/deployments_env.sh"

SEAL="$(cat "$here/seal.hex")"
IMAGE_ID="$(cat "$here/image_id.hex")"
JDIG="$(cat "$here/journal_digest.hex")"
BADJDIG="${JDIG%??}$(printf '%02x' $(( 0x${JDIG: -2} ^ 1 )))"

inv() { stellar contract invoke --network "$STELLAR_NETWORK" --source-account "$STELLAR_SOURCE" "$@"; }

echo "== 1. verifier.verify (known-good) — expect: null (Ok) =="
inv --id "$VERIFIER_ID" --send=yes -- \
  verify --seal "$SEAL" --image_id "$IMAGE_ID" --journal "$JDIG"

echo "== 2. NEGATIVE: tampered journal — expect: Contract error (InvalidProof) =="
if inv --id "$VERIFIER_ID" -- \
  verify --seal "$SEAL" --image_id "$IMAGE_ID" --journal "$BADJDIG"; then
  echo "FAIL: tampered receipt was accepted" >&2
  exit 1
else
  echo "OK: tampered receipt rejected as expected"
fi
