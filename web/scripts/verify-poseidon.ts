// Self-check: the in-browser Poseidon2 must reproduce the Rust crate's pinned
// TEST_VECTOR (hash2(1, 2)) byte-for-byte, and a full Merkle path must recompute
// and verify. Run: `node scripts/verify-poseidon.ts` from web/ (Node 23+ strips
// types). Exits non-zero on any mismatch.
import { hash2, hashLeaf, toBeBytes, toHex, rootFromPath, verifyInclusion, type PathStep } from '../lib/poseidon2.ts';

// crypto/src/lib.rs TEST_VECTOR (hash2(1,2)), 32-byte big-endian.
const TEST_VECTOR = '2afac3bdc3663b71eefeecdf21b147d0ba7dd7a169a7757c05ed6bfb065bffd2';

let failures = 0;
function check(name: string, cond: boolean, detail = '') {
  if (cond) {
    console.log(`  ok   ${name}`);
  } else {
    failures++;
    console.error(`  FAIL ${name} ${detail}`);
  }
}

const tv = toHex(toBeBytes(hash2(1n, 2n)));
check('hash2(1,2) == pinned TEST_VECTOR', tv === TEST_VECTOR, `got ${tv}`);

// Leaf hash must be domain-separated (differ from hash2 of same inputs).
check('hashLeaf != hash2 (domain separation)', toHex(toBeBytes(hashLeaf(7n, 9n))) !== toHex(toBeBytes(hash2(7n, 9n))));

// Build a tiny 2-leaf tree by hand and verify the path for leaf 0.
// leaves: (0, 5), (1, 7). root = hash2(hash2(leaf0, leaf1), 12).
const leaf0 = hashLeaf(0n, 5n);
const leaf1 = hashLeaf(1n, 7n);
const child = hash2(leaf0, leaf1);
const root = toHex(toBeBytes(hash2(child, 12n)));

const path: PathStep[] = [{ siblingHash: toHex(toBeBytes(leaf1)), siblingSum: 7, currentIsLeft: true }];
const good = verifyInclusion(0n, 5n, path, root);
check('valid inclusion verifies against root', good.ok, JSON.stringify(good));

const wrongBal = verifyInclusion(0n, 6n, path, root);
check('wrong balance does NOT verify', !wrongBal.ok);

// Non-canonical sibling (value + r) must be rejected.
const R = 21888242871839275222246405745257275088548364400416034343698204186575808495617n;
const nonCanon = (BigInt('0x' + toHex(toBeBytes(leaf1))) + R).toString(16).padStart(64, '0');
const bad = rootFromPath(0n, 5n, [{ siblingHash: nonCanon, siblingSum: 7, currentIsLeft: true }]);
check('non-canonical sibling rejected', !bad.ok, JSON.stringify(bad));

if (failures > 0) {
  console.error(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log('\nAll Poseidon2 self-checks passed — in-browser hash matches the on-chain params.');
