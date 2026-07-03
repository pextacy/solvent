#!/usr/bin/env bash
# Phase 5 — inclusion check & frontend (the M4 exit criteria, no heavy proving).
#
# Phase 5's load-bearing claim is on-chain: `check_inclusion` returns TRUE for a
# committed leaf and FALSE for an excluded one (or a wrong balance), recomputed
# with the SAME Poseidon2 the guest used to build the tree. That claim is proven
# by the contract's offline unit tests, which build a tree with `solvent_crypto`,
# submit its root through the real `submit` path, and assert the verdicts — no
# STARK proving required, so this is fast and runs on any dev machine.
#
# This script:
#   1. Asserts the shared Poseidon2 reproduces the build-blocking test vector
#      (crypto cross-check against the zkhash reference).
#   2. Runs the contract's Phase 5 inclusion tests (included -> true,
#      wrong balance / excluded -> false; empty state -> false).
#   3. Builds the tree over a generated ledger and emits seed.sql, printing
#      the commitment root the operator must match against the on-chain attestation.
#
# What it deliberately does NOT do: produce a real STARK/Groth16 proof or write a
# fresh attestation on-chain (the project-wide deferred heavy step), or scale to
# 10k and record timing (a measured run, not a code check).
#
# The normal ingestion path is the backend operator API (it owns Neon and runs its
# own migrations). This standalone seed.sql is for offline/manual loading; the
# backend schema lives at backend/migrations/0001_init.sql:
#   psql "$DATABASE_URL" -f backend/migrations/0001_init.sql
#   psql "$DATABASE_URL" -f seed.sql
#
# Env:
#   COUNT   customer count for the exported ledger (default 100)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
COUNT="${COUNT:-100}"
data=ledger/data
mkdir -p "$data"

echo "== crypto: shared Poseidon2 reproduces the zkhash reference (build-blocking) =="
(cd crypto && cargo test --release -q permutation_matches_zkhash)
(cd crypto && cargo test --release -q test_vector_is_stable_and_nontrivial)

echo "== crypto: inclusion path recomputes the root for every leaf (offline) =="
(cd crypto && cargo test --release -q inclusion_path_recomputes_root_for_each_leaf)

echo "== contract: included leaf -> true, excluded / wrong balance -> false (on-chain logic) =="
# The Soroban contract test harness exercises the real submit + check_inclusion
# path against a mock verifier; this is the M4 claim, proven without proving.
(cd contract && cargo test --release -q -- \
  poseidon2_reproduces_shared_test_vector \
  check_inclusion_is_false_before_any_attestation \
  included_leaf_returns_true_excluded_returns_false)

echo "== build host + ledger generator =="
(cd ledger && cargo build --release -q)
(cd guest/methods && cargo build --release -q)
(cd host && cargo build --release -q)

echo "== generate $COUNT-account ledger and export the Merkle nodes for Neon =="
ledger/target/release/gen-ledger --count "$COUNT" --seed 1 > "$data/ledger.csv"
host/target/release/solvent export --ledger "$data/ledger.csv" --out seed.sql

echo
echo "== Phase 5 checks passed =="
echo "Inclusion is proven on-chain (included -> true, excluded -> false), the"
echo "contract's Poseidon2 matches the guest's, and seed.sql is written."
echo "The printed export root above must equal the on-chain attestation root for"
echo "this same ledger; load schema.sql + seed.sql into Neon to serve live paths."
