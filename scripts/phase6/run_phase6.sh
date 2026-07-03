#!/usr/bin/env bash
# Phase 6 — hardening & the final end-to-end pass.
#
# Phase 6 has two parts with very different cost:
#
#   A. HARDENING re-checks (the M5 security properties). Light, deterministic,
#      and runnable on ANY machine — NO STARK proving. This script runs them by
#      default:
#        1. The shared Poseidon2 reproduces the build-blocking test vector
#           (guest == contract hash, by construction).
#        2. A NEGATIVE-balance leaf BLOCKS proof generation — the guest's
#           non-negative constraint makes execution fail (the defense against
#           liability under-reporting). Verified in the executor (no proof needed:
#           the guest panics during execution, long before any STARK work).
#        3. An EXCLUDED leaf / wrong balance returns FALSE from check_inclusion,
#           while a committed leaf returns TRUE — the contract's real submit +
#           check_inclusion path against a mock verifier.
#
#   B. The FINAL END-TO-END pass (the deferred heavy step). A real STARK proof +
#      STARK->Groth16 wrap + on-chain submit over the live reserves. This is
#      CPU-heavy: a 100-account proof is ~hours on an Apple M3 (no local GPU),
#      and the Groth16 wrap needs Docker. It is GATED behind RUN_E2E=1 and is OFF
#      by default, so this script never melts the dev machine. See "Remote
#      proving" below to run the proof OFF this machine.
#
# Remote proving (do NOT grind the local CPU): the host calls risc0's
# `default_prover()`, which honors the RISC0_PROVER environment variable. Point
# it at a remote prover and the STARK + Groth16 work happens off this machine —
# no code change:
#     export RISC0_PROVER=bonsai
#     export BONSAI_API_URL=...   BONSAI_API_KEY=...
#   (confirm remote-prover availability for your risc0 version before relying on
#    it; otherwise run part B on a GPU machine.)
#
# Env:
#   COUNT     customer count for the generated ledger (default 100)
#   RUN_E2E   set to 1 to actually run part B (default unset = print the command)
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

echo "############################################################"
echo "# Phase 6A — hardening re-checks (no proving, any machine)  #"
echo "############################################################"

echo "== [1] shared Poseidon2 reproduces the build-blocking test vector =="
# Guest, host, and contract all obtain Poseidon2 from solvent_crypto, so this one
# value proves they agree; the cross-check against the zkhash reference is the
# ground truth. A mismatch is a build-blocking failure.
(cd crypto && cargo test --release -q permutation_matches_zkhash)
(cd crypto && cargo test --release -q test_vector_is_stable_and_nontrivial)

echo "== build host + ledger generator =="
(cd ledger && cargo build --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)

echo "== [2] NEGATIVE leaf BLOCKS proof generation (under-reporting defense) =="
# Generate a clean ledger, then flip one balance negative. The guest asserts
# `balance >= 0` before building the tree, so the executor must FAIL. We assert
# the failure: a passing exec here would mean the defense is gone.
ledger/target/release/gen-ledger --count 8 --seed 1 > "$data/ledger_p6.csv"
# Rewrite the balance field in place and re-emit the WHOLE record (OFS=FS=,), so
# a future CSV column addition can't silently drop data. Same snippet as phase2.
awk 'BEGIN{FS=OFS=","} NR==5{$2=-500000} {print}' "$data/ledger_p6.csv" > "$data/ledger_p6_neg.csv"
echo "-- injected negative balance into row 4 of $data/ledger_p6_neg.csv:"
grep -- "-" "$data/ledger_p6_neg.csv" || true
if $BIN exec --ledger "$data/ledger_p6_neg.csv" --margin 0 --ts 1700000000 >/dev/null 2>&1; then
  echo "FAIL: a negative-balance leaf was accepted — the non-negative constraint is broken."
  exit 1
fi
echo "OK: the negative leaf was REJECTED (guest panicked; no proof can be produced)."

echo "== [3] excluded / wrong-balance leaf -> FALSE, committed leaf -> TRUE =="
# The Soroban contract test harness runs the real submit + check_inclusion path
# against a mock verifier — the M4/M5 inclusion claim, proven without proving.
(cd contract && cargo test --release -q -- \
  poseidon2_reproduces_shared_test_vector \
  check_inclusion_is_false_before_any_attestation \
  included_leaf_returns_true_excluded_returns_false)

echo
echo "== Phase 6A hardening passed =="
echo "Negative leaf blocks proving; excluded/wrong-balance leaf returns false;"
echo "guest and contract share one Poseidon2. These are the M5 security properties."

echo
echo "############################################################"
echo "# Phase 6B — final end-to-end pass (heavy; gated)          #"
echo "############################################################"
echo "Generate a real Groth16 attestation over the LIVE reserves and write it"
echo "on-chain, then exercise inclusion through the contract. This is the deferred"
echo "heavy step (~hours of STARK proving on a CPU; Groth16 wrap needs Docker)."
echo

# Derive the prover account from the signing identity so it always matches the
# key that will sign the submit — otherwise a stale PROVER carried over from
# deployments.env.example (a hardcoded GACUAX... address) makes the contract's
# prover-auth check reject the tx after hours of proving. phase3/reprove_submit
# derive it the same way; fall back to the sourced value only if the CLI/identity
# isn't available (e.g. just printing the command on an unconfigured machine).
if PROVER_DERIVED="$(stellar keys address "$STELLAR_SOURCE" 2>/dev/null)"; then
  PROVER="$PROVER_DERIVED"
fi
: "${PROVER:?PROVER is unset and could not be derived from STELLAR_SOURCE}"

E2E_CMD=( env \
  APP_ID="${APP_ID}" STELLAR_SOURCE="${STELLAR_SOURCE}" PROVER="${PROVER}" \
  STELLAR_NETWORK="${STELLAR_NETWORK:-testnet}" \
  "$BIN" submit --ledger "$data/ledger.csv" --reserves "$RESERVES_FILE" --ts "$(date +%s)" )

if [[ "${RUN_E2E:-}" == "1" ]]; then
  echo "RUN_E2E=1 — generating the $COUNT-account ledger and running the real proof."
  echo "(Run with RISC0_PROVER=bonsai + BONSAI_API_* to prove OFF this machine.)"
  ledger/target/release/gen-ledger --count "$COUNT" --seed 1 > "$data/ledger.csv"
  "${E2E_CMD[@]}"
  echo
  echo "After submit, export the same ledger for the inclusion UI and load Neon"
  echo "(the backend owns Neon and migrates it; this seed is for offline loading):"
  echo "  $BIN export --ledger $data/ledger.csv --out seed.sql"
  echo "  psql \"\$DATABASE_URL\" -f backend/migrations/0001_init.sql && psql \"\$DATABASE_URL\" -f seed.sql"
else
  echo "RUN_E2E is not set — NOT running the heavy proof (this machine is spared)."
  echo "When ready (ideally with remote/GPU proving), run:"
  echo
  echo "  ledger/target/release/gen-ledger --count $COUNT --seed 1 > $data/ledger.csv"
  printf '  %q ' "${E2E_CMD[@]}"; echo
  echo
  echo "The submit confirms latest().root matches the proof. The printed export"
  echo "root must equal the on-chain attestation root for the same ledger."
fi
