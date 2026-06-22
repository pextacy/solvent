// Assemble a customer's inclusion path from the Merkle nodes stored in Neon.
//
// No hashing happens here: the path is pure index arithmetic over the stored
// node table. All Poseidon2 hashing lives in Rust (the guest that built the tree
// and the contract that recomputes the path). This handler only selects the
// sibling nodes the contract needs.

import { fetchNodes, maxLevel } from './db';
import type { InclusionStep } from './stellar';

/**
 * Build the inclusion path for the leaf at `leafIndex`, walking from the leaf
 * level up to (but not including) the single root level. The tree is padded to a
 * power of two, so every sibling — including padding nodes — exists in storage.
 */
export async function assemblePath(leafIndex: number): Promise<InclusionStep[]> {
  const top = await maxLevel();
  if (top === null) {
    throw new Error('no Merkle nodes loaded; run `solvent export` and load web/db/seed.sql');
  }

  // Which (level, sibling-index) nodes the path needs, and the running node's side.
  const coords: Array<[number, number]> = [];
  const currentIsLeft: boolean[] = [];
  let idx = leafIndex;
  for (let level = 0; level < top; level++) {
    coords.push([level, idx ^ 1]);
    currentIsLeft.push(idx % 2 === 0);
    idx = Math.floor(idx / 2);
  }

  const nodes = await fetchNodes(coords);
  const byKey = new Map(nodes.map((n) => [`${n.level}:${n.idx}`, n]));

  const path: InclusionStep[] = [];
  for (let level = 0; level < top; level++) {
    const sibling = coords[level][1];
    const node = byKey.get(`${level}:${sibling}`);
    if (!node) {
      throw new Error(`missing Merkle node at level ${level}, index ${sibling}`);
    }
    path.push({
      sibling_hash: Buffer.from(node.hash, 'hex'),
      sibling_sum: BigInt(node.subtree_sum),
      current_is_left: currentIsLeft[level],
    });
  }
  return path;
}
