#!/usr/bin/env bash
# Tier-2 spike: bind reserves to Stellar's on-chain ledger state (bucketListHash).
#
# Tier 1 (shipped) sums R in-circuit from per-account balances, but those balances
# are still host-attested. Tier 2 proves each reserve balance's inclusion under the
# ledger's `bucketListHash` so R is bound to authenticated on-chain state. The
# in-circuit verification primitive is DONE and unit-tested:
#   crypto/src/bucket.rs :: verify_sha256_inclusion  (RISC Zero accelerates SHA-256)
#
# This script de-risks the remaining INPUT side by confirming the public anchor —
# `bucketListHash` — is obtainable from real network data, and prints the precise
# remaining work. It only READS the network.
#
# Env:
#   HORIZON_URL  (default: https://horizon-testnet.stellar.org)
set -euo pipefail
HORIZON_URL="${HORIZON_URL:-https://horizon-testnet.stellar.org}"

echo "== Tier-2 spike: locating bucketListHash on $HORIZON_URL =="
latest="$(curl -s "$HORIZON_URL/ledgers?order=desc&limit=1")"
seq="$(printf '%s' "$latest" | sed -n 's/.*"sequence":\([0-9]*\).*/\1/p' | head -1)"
echo "latest ledger sequence: ${seq:-<unknown>}"

# The LedgerHeader (which carries bucketListHash) travels as base64 XDR on the
# ledger record. Pull it so we can confirm it is present and decodable.
hdr="$(curl -s "$HORIZON_URL/ledgers/$seq" | sed -n 's/.*"header_xdr":"\([^"]*\)".*/\1/p' | head -1)"
if [[ -n "$hdr" ]]; then
  echo "header_xdr present (${#hdr} base64 chars)."
  if command -v stellar >/dev/null 2>&1; then
    echo "decode it to read bucketListHash, e.g.:"
    echo "  stellar xdr decode --type LedgerHeader --output json <<< '$hdr' | jq .bucket_list_hash"
  fi
else
  echo "could not extract header_xdr from the ledger record (Horizon shape may differ)."
fi

cat <<'NEXT'

== Remaining Tier-2 work (the integration the primitive plugs into) ==
  1. Pin `bucketListHash` (from the LedgerHeader at the bound reserve_sequence) as
     a PUBLIC input, and commit it to the attestation journal so a verifier sees
     exactly which on-chain state R was bound to. (Journal + contract change:
     extend PublicOutputs / JOURNAL_LEN.)
  2. For each reserve account, fetch its LedgerEntry and the bucket inclusion path
     from a Stellar history archive (XDR `BucketEntry`), and encode the leaf hash
     with stellar-core's EXACT convention.
  3. In the guest, call crypto::bucket::verify_sha256_inclusion(leaf, proof, root)
     for each reserve account under the pinned bucketListHash, and only count a
     balance toward R once its inclusion verifies.

  The cryptographic core (step 3's verifier) is implemented and tested today;
  steps 1–2 are the data/protocol plumbing this spike scopes.
NEXT
