//! SHA-256 Merkle inclusion — the cryptographic core of Tier-2 reserve binding.
//!
//! Today the reserve total `R` is summed in-circuit from per-account balances
//! (Tier 1), but those balances are still host-attested: nothing in the proof
//! ties them to authenticated on-chain state. Tier 2 closes that by proving each
//! reserve balance's inclusion under Stellar's `bucketListHash` — the SHA-256 hash
//! of the ledger's entire bucket list, carried in every `LedgerHeader`. Pin that
//! hash as a public input and have the guest verify each reserve entry's inclusion
//! under it before counting its balance, and `R` becomes bound to on-chain state
//! rather than host-attested.
//!
//! This module is that verification primitive: a generic binary SHA-256 Merkle
//! inclusion check, `no_std`, usable inside the guest (RISC Zero accelerates
//! SHA-256). It is intentionally convention-agnostic — the caller supplies leaf
//! hashes and sibling order. Matching stellar-core's EXACT bucket-entry leaf
//! encoding and tree shape (XDR `BucketEntry`, level/bucket structure) is the
//! remaining integration the Tier-2 spike pins down (see scripts/tier2/), which
//! is why this ships as a tested primitive rather than a wired-in proof path.

use alloc::vec::Vec;
use sha2::{Digest, Sha256};

/// SHA-256 of `bytes`.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().into()
}

/// SHA-256 of the concatenation `left || right` — the internal-node convention.
pub fn sha256_node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(left);
    h.update(right);
    h.finalize().into()
}

/// One step of a SHA-256 Merkle inclusion path: the sibling hash and whether the
/// running node is the left child at this level.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BucketProofStep {
    pub sibling: [u8; 32],
    /// True when the running node is the left child (sibling on the right).
    pub current_is_left: bool,
}

/// Recompute the Merkle root from a leaf hash and its inclusion path.
pub fn root_from_sha256_path(leaf_hash: [u8; 32], proof: &[BucketProofStep]) -> [u8; 32] {
    let mut cur = leaf_hash;
    for step in proof {
        cur = if step.current_is_left {
            sha256_node(&cur, &step.sibling)
        } else {
            sha256_node(&step.sibling, &cur)
        };
    }
    cur
}

/// Verify that `leaf_hash` is included under `root` via `proof`. Constant-shape
/// (no early return on the comparison) — the recompute always runs the full path.
pub fn verify_sha256_inclusion(
    leaf_hash: [u8; 32],
    proof: &[BucketProofStep],
    root: &[u8; 32],
) -> bool {
    &root_from_sha256_path(leaf_hash, proof) == root
}

/// Build a full binary SHA-256 Merkle tree over `leaves` and return every level
/// bottom-up (`levels[0]` = leaves, last = root). Leaves are padded to a power of
/// two by duplicating the last leaf — a common convention; stellar-core's exact
/// padding is part of the Tier-2 spike. Used by tests and by tooling that builds
/// inclusion proofs off-chain. Returns empty for no leaves.
pub fn build_sha256_levels(leaves: &[[u8; 32]]) -> Vec<Vec<[u8; 32]>> {
    if leaves.is_empty() {
        return Vec::new();
    }
    let mut level: Vec<[u8; 32]> = leaves.to_vec();
    let mut n = 1usize;
    while n < level.len() {
        n <<= 1;
    }
    while level.len() < n {
        let last = *level.last().unwrap();
        level.push(last);
    }
    let mut levels = Vec::new();
    levels.push(level);
    while levels.last().unwrap().len() > 1 {
        let cur = levels.last().unwrap();
        let mut next = Vec::with_capacity(cur.len() / 2);
        let mut i = 0;
        while i < cur.len() {
            next.push(sha256_node(&cur[i], &cur[i + 1]));
            i += 2;
        }
        levels.push(next);
    }
    levels
}

/// Assemble the inclusion proof for the leaf at `index` from a built tree.
pub fn sha256_inclusion_proof(
    levels: &[Vec<[u8; 32]>],
    index: usize,
) -> Option<Vec<BucketProofStep>> {
    let leaf_count = levels.first()?.len();
    if index >= leaf_count {
        return None;
    }
    let mut proof = Vec::with_capacity(levels.len().saturating_sub(1));
    let mut idx = index;
    for level in &levels[..levels.len() - 1] {
        let sibling = idx ^ 1;
        proof.push(BucketProofStep {
            sibling: level[sibling],
            current_is_left: idx % 2 == 0,
        });
        idx >>= 1;
    }
    Some(proof)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(n: u8) -> [u8; 32] {
        sha256(&[n])
    }

    #[test]
    fn sha256_is_stable_and_nontrivial() {
        assert_eq!(sha256(b"abc"), sha256(b"abc"));
        assert_ne!(sha256(b"abc"), [0u8; 32]);
        // Known SHA-256("abc") prefix, as a tripwire on the hash itself.
        assert_eq!(sha256(b"abc")[0], 0xba);
        assert_eq!(sha256(b"abc")[1], 0x78);
    }

    #[test]
    fn inclusion_verifies_for_every_leaf() {
        for n in [1usize, 2, 3, 4, 5, 8, 13] {
            let leaves: Vec<[u8; 32]> = (0..n as u8).map(leaf).collect();
            let levels = build_sha256_levels(&leaves);
            let root = *levels.last().unwrap().first().unwrap();
            for (i, &lh) in leaves.iter().enumerate() {
                let proof = sha256_inclusion_proof(&levels, i).unwrap();
                assert!(verify_sha256_inclusion(lh, &proof, &root), "n={n} leaf {i}");
            }
        }
    }

    #[test]
    fn wrong_leaf_does_not_verify() {
        let leaves: Vec<[u8; 32]> = (0..4u8).map(leaf).collect();
        let levels = build_sha256_levels(&leaves);
        let root = *levels.last().unwrap().first().unwrap();
        let proof = sha256_inclusion_proof(&levels, 1).unwrap();
        // Real leaf 1 verifies; a different leaf hash with leaf-1's path does not.
        assert!(verify_sha256_inclusion(leaves[1], &proof, &root));
        assert!(!verify_sha256_inclusion(leaf(99), &proof, &root));
    }

    #[test]
    fn tampered_sibling_does_not_verify() {
        let leaves: Vec<[u8; 32]> = (0..4u8).map(leaf).collect();
        let levels = build_sha256_levels(&leaves);
        let root = *levels.last().unwrap().first().unwrap();
        let mut proof = sha256_inclusion_proof(&levels, 0).unwrap();
        proof[0].sibling[0] ^= 0xff;
        assert!(!verify_sha256_inclusion(leaves[0], &proof, &root));
    }

    #[test]
    fn flipped_side_does_not_verify() {
        let leaves: Vec<[u8; 32]> = (0..4u8).map(leaf).collect();
        let levels = build_sha256_levels(&leaves);
        let root = *levels.last().unwrap().first().unwrap();
        let mut proof = sha256_inclusion_proof(&levels, 0).unwrap();
        proof[0].current_is_left = !proof[0].current_is_left;
        assert!(!verify_sha256_inclusion(leaves[0], &proof, &root));
    }

    #[test]
    fn wrong_root_does_not_verify() {
        let leaves: Vec<[u8; 32]> = (0..4u8).map(leaf).collect();
        let levels = build_sha256_levels(&leaves);
        let proof = sha256_inclusion_proof(&levels, 0).unwrap();
        assert!(!verify_sha256_inclusion(leaves[0], &proof, &[0xabu8; 32]));
    }

    #[test]
    fn out_of_range_index_is_none() {
        let leaves: Vec<[u8; 32]> = (0..3u8).map(leaf).collect();
        let levels = build_sha256_levels(&leaves);
        assert!(sha256_inclusion_proof(&levels, 4).is_none());
        assert!(sha256_inclusion_proof(&[], 0).is_none());
    }
}
