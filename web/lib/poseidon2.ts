// Poseidon2-over-BN254 + Merkle-sum inclusion verification, in pure TypeScript
// (BigInt). A faithful port of the Rust `solvent_crypto` crate, using the SAME
// build-generated round constants (see poseidon2-constants.ts), so the root this
// recomputes is byte-for-byte the root the guest committed and the Soroban
// contract verifies. This lets a customer verify inclusion entirely in their own
// browser — no trust in the Solvent server.
//
// The pinned test vector hash2(1, 2) is asserted in scripts/verify-poseidon.mjs
// against the Rust crate's TEST_VECTOR, so any drift in params fails loudly.

import { ROUNDS, ROUNDS_F_BEGIN, ROUNDS_P, RC, MAT_DIAG_M1 } from './poseidon2-constants.ts';

// BN254 scalar field modulus r.
export const R = 21888242871839275222246405745257275088548364400416034343698204186575808495617n;

const LEAF_DOMAIN = 1n;

function mod(x: bigint): bigint {
  const m = x % R;
  return m >= 0n ? m : m + R;
}

// x^5 S-box.
function sbox(x: bigint): bigint {
  const x2 = mod(x * x);
  const x4 = mod(x2 * x2);
  return mod(x4 * x);
}

// External MDS layer for t=3: s_i += (s0+s1+s2).
function matmulExternal(s: bigint[]): void {
  const sum = mod(s[0] + s[1] + s[2]);
  s[0] = mod(s[0] + sum);
  s[1] = mod(s[1] + sum);
  s[2] = mod(s[2] + sum);
}

// Internal layer: s_i = s_i * diag[i] + sum.
function matmulInternal(s: bigint[]): void {
  const sum = mod(s[0] + s[1] + s[2]);
  s[0] = mod(s[0] * MAT_DIAG_M1[0] + sum);
  s[1] = mod(s[1] * MAT_DIAG_M1[1] + sum);
  s[2] = mod(s[2] * MAT_DIAG_M1[2] + sum);
}

// The full Poseidon2 permutation (line-for-line with the Rust port).
export function permutation(input: [bigint, bigint, bigint]): [bigint, bigint, bigint] {
  const s: bigint[] = [mod(input[0]), mod(input[1]), mod(input[2])];
  matmulExternal(s);

  for (let r = 0; r < ROUNDS_F_BEGIN; r++) {
    for (let i = 0; i < 3; i++) s[i] = mod(s[i] + RC[r][i]);
    for (let i = 0; i < 3; i++) s[i] = sbox(s[i]);
    matmulExternal(s);
  }

  const pEnd = ROUNDS_F_BEGIN + ROUNDS_P;
  for (let r = ROUNDS_F_BEGIN; r < pEnd; r++) {
    s[0] = mod(s[0] + RC[r][0]);
    s[0] = sbox(s[0]);
    matmulInternal(s);
  }

  for (let r = pEnd; r < ROUNDS; r++) {
    for (let i = 0; i < 3; i++) s[i] = mod(s[i] + RC[r][i]);
    for (let i = 0; i < 3; i++) s[i] = sbox(s[i]);
    matmulExternal(s);
  }
  return [s[0], s[1], s[2]];
}

// 2-to-1 compression: permutation([a, b, 0])[0] — the internal node hash.
export function hash2(a: bigint, b: bigint): bigint {
  return permutation([a, b, 0n])[0];
}

// Domain-separated leaf hash: permutation([id, balance, LEAF_DOMAIN])[0].
export function hashLeaf(id: bigint, balance: bigint): bigint {
  return permutation([id, balance, LEAF_DOMAIN])[0];
}

// 32-byte big-endian encoding of a field element.
export function toBeBytes(x: bigint): Uint8Array {
  const out = new Uint8Array(32);
  let v = mod(x);
  for (let i = 31; i >= 0; i--) {
    out[i] = Number(v & 0xffn);
    v >>= 8n;
  }
  return out;
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

function fromHex(hex: string): Uint8Array {
  const h = hex.startsWith('0x') ? hex.slice(2) : hex;
  if (h.length % 2 !== 0) throw new Error('odd-length hex');
  const out = new Uint8Array(h.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(h.slice(i * 2, i * 2 + 2), 16);
  return out;
}

function bytesToBigInt(bytes: Uint8Array): bigint {
  let v = 0n;
  for (const b of bytes) v = (v << 8n) | BigInt(b);
  return v;
}

export type PathStep = {
  siblingHash: string; // 32-byte hex (64 chars), canonical big-endian
  siblingSum: string | number | bigint;
  currentIsLeft: boolean;
};

export type InclusionResult =
  | { ok: true; root: string }
  | { ok: false; root: string | null; reason: string };

// Recompute the Merkle-sum root from a leaf (id, balance) and its inclusion path,
// exactly as the contract's check_inclusion does — including the canonical-encoding
// guard and the u64 subtree-sum overflow latch. Returns the recomputed root hex on
// success, or a reason on failure. Does NOT compare to any attested root; the
// caller does that so a mismatch is explicit.
export function rootFromPath(id: bigint, balance: bigint, path: PathStep[]): InclusionResult {
  const U64_MAX = (1n << 64n) - 1n;
  if (balance < 0n || balance > U64_MAX) return { ok: false, root: null, reason: 'balance out of u64 range' };

  let cur = hashLeaf(id, balance);
  let sum = balance;

  for (const step of path) {
    let sibBytes: Uint8Array;
    try {
      sibBytes = fromHex(step.siblingHash);
    } catch {
      return { ok: false, root: null, reason: 'sibling hash is not valid hex' };
    }
    if (sibBytes.length !== 32) return { ok: false, root: null, reason: 'sibling hash must be 32 bytes' };

    // Canonical-encoding guard: reject a sibling >= r (it would alias a real node
    // hash), matching the on-chain InclusionVerifier exactly.
    const sib = bytesToBigInt(sibBytes);
    if (sib >= R) return { ok: false, root: null, reason: 'non-canonical sibling encoding' };

    const sibSum = BigInt(step.siblingSum);
    if (sibSum < 0n || sibSum > U64_MAX) return { ok: false, root: null, reason: 'sibling sum out of u64 range' };

    const child = step.currentIsLeft ? hash2(cur, sib) : hash2(sib, cur);
    sum = sum + sibSum;
    if (sum > U64_MAX) return { ok: false, root: null, reason: 'subtree-sum overflow' };
    cur = hash2(child, sum);
  }
  return { ok: true, root: toHex(toBeBytes(cur)) };
}

// Verify an inclusion receipt entirely client-side: recompute the root and compare
// (case-insensitively) to the attested root.
export function verifyInclusion(
  id: bigint,
  balance: bigint,
  path: PathStep[],
  attestedRootHex: string,
): InclusionResult {
  const res = rootFromPath(id, balance, path);
  if (!res.ok) return res;
  const want = (attestedRootHex.startsWith('0x') ? attestedRootHex.slice(2) : attestedRootHex).toLowerCase();
  if (res.root.toLowerCase() !== want) {
    return { ok: false, root: res.root, reason: 'recomputed root does not match the attested root' };
  }
  return res;
}
