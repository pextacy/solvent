// Neon (serverless Postgres) access. Holds only generated data (the ledger) and
// derivations of real artifacts (the attestation mirror, the Merkle nodes).

import { neon } from '@neondatabase/serverless';
import { databaseUrl } from './config';

export type DbAttestation = {
  result: boolean;
  timestamp: string; // bigint as string
  root: string;
  prover: string;
  reserve_sequence: string;
  mirrored_at: string;
};

export type LedgerRow = { customer_id: string; leaf_index: number; balance: string };
export type NodeRow = { level: number; idx: number; hash: string; subtree_sum: string };

function sql() {
  return neon(databaseUrl());
}

/** Look up a generated customer by the identifier the UI accepts. */
export async function findLedgerEntry(customerId: string): Promise<LedgerRow | null> {
  const db = sql();
  const rows = (await db`
    SELECT customer_id, leaf_index, balance
    FROM ledger_entries
    WHERE customer_id = ${customerId}
    LIMIT 1
  `) as LedgerRow[];
  return rows[0] ?? null;
}

/** Fetch specific (level, idx) nodes used to assemble an inclusion path. */
export async function fetchNodes(coords: Array<[number, number]>): Promise<NodeRow[]> {
  if (coords.length === 0) return [];
  const db = sql();
  const levels = coords.map((c) => c[0]);
  const idxs = coords.map((c) => c[1]);
  // Match each (level, idx) pair via unnest so the query stays a single round-trip.
  const rows = (await db`
    SELECT m.level, m.idx, m.hash, m.subtree_sum
    FROM merkle_nodes m
    JOIN unnest(${levels}::int[], ${idxs}::bigint[]) AS w(level, idx)
      ON m.level = w.level AND m.idx = w.idx
  `) as NodeRow[];
  return rows;
}

/** Highest level present in the tree (the root level). null if no nodes loaded. */
export async function maxLevel(): Promise<number | null> {
  const db = sql();
  const rows = (await db`SELECT max(level) AS max FROM merkle_nodes`) as Array<{ max: number | null }>;
  return rows[0]?.max ?? null;
}

export type LedgerStats = { customers: number; leafSlots: number; treeDepth: number };

/**
 * The real shape of the committed Merkle-sum tree: how many generated customers
 * are in the set, the padded leaf-slot count, and the tree depth. Derived purely
 * from the stored generated ledger and the real Merkle nodes — no balances and no
 * totals are read or returned. `null` when the tree has not been loaded.
 */
export async function ledgerStats(): Promise<LedgerStats | null> {
  const db = sql();
  const rows = (await db`
    SELECT
      (SELECT count(*) FROM ledger_entries)               AS customers,
      (SELECT count(*) FROM merkle_nodes WHERE level = 0) AS leaf_slots,
      (SELECT max(level) FROM merkle_nodes)               AS tree_depth
  `) as Array<{ customers: string | number; leaf_slots: string | number; tree_depth: number | null }>;
  const r = rows[0];
  if (!r || r.tree_depth === null) return null;
  return {
    customers: Number(r.customers),
    leafSlots: Number(r.leaf_slots),
    treeDepth: Number(r.tree_depth),
  };
}

/** Attestation history mirror, newest first. */
export async function attestationHistory(limit = 25): Promise<DbAttestation[]> {
  const db = sql();
  return (await db`
    SELECT result, timestamp, root, prover, reserve_sequence, mirrored_at
    FROM attestations
    ORDER BY timestamp DESC, id DESC
    LIMIT ${limit}
  `) as DbAttestation[];
}

/** Mirror a real on-chain attestation. Idempotent on (root, timestamp). */
export async function mirrorAttestation(a: {
  result: boolean;
  timestamp: string;
  root: string;
  prover: string;
  reserve_sequence: string;
}): Promise<void> {
  const db = sql();
  await db`
    INSERT INTO attestations (result, timestamp, root, prover, reserve_sequence)
    VALUES (${a.result}, ${a.timestamp}, ${a.root}, ${a.prover}, ${a.reserve_sequence})
    ON CONFLICT (root, timestamp) DO NOTHING
  `;
}
