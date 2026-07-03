//! Inclusion-path assembly + verification, built on the shared `solvent_crypto`.
//!
//! The path itself is pure index arithmetic over the stored Merkle nodes — no
//! hashing happens during assembly. Verification uses `solvent_crypto`'s
//! `root_from_path`, which is the EXACT Poseidon2 the on-chain contract runs in
//! `check_inclusion`. So recomputing against the on-chain attestation root (which
//! the indexer mirrors from the chain) yields the same verdict the contract would.

use solvent_crypto::{root_from_path, Node, PathStep, Poseidon2};

use crate::error::{AppError, AppResult};

/// A sibling node needed by an inclusion path, keyed by its tree position.
#[derive(Debug, Clone)]
pub struct StoredNode {
    pub level: i32,
    pub idx: i64,
    pub hash: String,
    pub subtree_sum: i64,
}

/// Which (level, sibling-index) coordinates the path for `leaf_index` needs, given
/// the root is at `top_level`. Returned with the running node's side at each level
/// so the caller can pair siblings with `current_is_left`.
pub fn path_coords(leaf_index: i64, top_level: i32) -> Vec<(i32, i64, bool)> {
    let mut out = Vec::with_capacity(top_level.max(0) as usize);
    let mut idx = leaf_index;
    for level in 0..top_level {
        out.push((level, idx ^ 1, idx % 2 == 0));
        idx /= 2;
    }
    out
}

/// Assemble the ordered inclusion path from the sibling nodes fetched for
/// `path_coords`. Fails if any expected sibling is missing (a corrupt tree).
pub fn assemble_path(
    leaf_index: i64,
    top_level: i32,
    nodes: &[StoredNode],
) -> AppResult<Vec<PathStep>> {
    let coords = path_coords(leaf_index, top_level);
    let mut path = Vec::with_capacity(coords.len());
    for (level, sibling_idx, current_is_left) in coords {
        let node = nodes
            .iter()
            .find(|n| n.level == level && n.idx == sibling_idx)
            .ok_or_else(|| {
                AppError::Internal(anyhow::anyhow!(
                    "missing Merkle node at level {level}, index {sibling_idx}"
                ))
            })?;
        // A subtree sum is a non-negative balance total. A negative value means a
        // corrupt node row; treat it as an error rather than wrapping to a huge
        // u64 (which would silently corrupt the recomputed root).
        let sibling_sum = u64::try_from(node.subtree_sum).map_err(|_| {
            AppError::Internal(anyhow::anyhow!(
                "negative subtree_sum at level {level}, index {sibling_idx}; corrupt Merkle node"
            ))
        })?;
        path.push(PathStep {
            sibling_hash: parse_hash(&node.hash)?,
            sibling_sum,
            current_is_left,
        });
    }
    Ok(path)
}

/// Recompute the Merkle-sum root from `(leaf_index, balance)` and `path`, and
/// report whether it equals the attested `root_hex`. This is the contract's
/// `check_inclusion` computation, run locally against the on-chain root.
pub fn verify_inclusion(
    leaf_index: i64,
    balance: u64,
    path: &[PathStep],
    root_hex: &str,
) -> AppResult<bool> {
    let pos = Poseidon2::new();
    let computed = match root_from_path(&pos, leaf_index as u64, balance, path) {
        Some(r) => r,
        None => return Ok(false), // subtree-sum overflow => real negative result
    };
    let want = parse_hash(root_hex)?;
    Ok(computed == want)
}

/// Convert the contract's `InclusionStep` JSON shape (for an authoritative on-chain
/// `check_inclusion` call) from our path steps.
pub fn path_to_scval_json(path: &[PathStep]) -> serde_json::Value {
    serde_json::Value::Array(
        path.iter()
            .map(|s| {
                // The `stellar` CLI expects sibling_sum as a JSON number (u64),
                // not a string, and sibling_hash as a 64-char hex string. See
                // `check_inclusion --help`: { current_is_left, sibling_hash, sibling_sum }.
                serde_json::json!({
                    "sibling_hash": hex::encode(s.sibling_hash),
                    "sibling_sum": s.sibling_sum,
                    "current_is_left": s.current_is_left,
                })
            })
            .collect(),
    )
}

/// Decode a 64-char hex node/root hash into 32 bytes.
fn parse_hash(hex_str: &str) -> AppResult<[u8; 32]> {
    let bytes = hex::decode(hex_str)
        .map_err(|_| AppError::BadRequest(format!("invalid hex hash: {hex_str}")))?;
    if bytes.len() != 32 {
        return Err(AppError::BadRequest(format!(
            "hash must be 32 bytes, got {}",
            bytes.len()
        )));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Re-export `build_levels`-style output as the rows we persist. Given a committed
/// ledger's leaves, produce every (level, idx, hash, sum) node row.
pub fn tree_node_rows(leaves: &[(u64, u64)]) -> Vec<(i32, i64, String, i64)> {
    let pos = Poseidon2::new();
    let levels: Vec<Vec<Node>> = solvent_crypto::build_levels(&pos, leaves);
    let mut rows = Vec::new();
    for (level, nodes) in levels.iter().enumerate() {
        for (idx, n) in nodes.iter().enumerate() {
            rows.push((level as i32, idx as i64, hex::encode(n.hash), n.sum as i64));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a real Poseidon2 Merkle-sum tree from `leaves` (id == leaf_index) and
    /// return its stored sibling nodes, the root level, and the root hash. Mirrors
    /// exactly what the backend persists at commit time.
    fn build(leaves: &[(u64, u64)]) -> (Vec<StoredNode>, i32, String) {
        let rows = tree_node_rows(leaves);
        let top = rows.iter().map(|r| r.0).max().unwrap();
        let root = rows
            .iter()
            .find(|r| r.0 == top && r.1 == 0)
            .map(|r| r.2.clone())
            .unwrap();
        let nodes = rows
            .into_iter()
            .map(|(level, idx, hash, subtree_sum)| StoredNode {
                level,
                idx,
                hash,
                subtree_sum,
            })
            .collect();
        (nodes, top, root)
    }

    #[test]
    fn path_coords_walks_siblings_and_sides() {
        assert_eq!(path_coords(2, 2), vec![(0, 3, true), (1, 0, false)]);
        assert_eq!(path_coords(3, 2), vec![(0, 2, false), (1, 0, false)]);
        assert_eq!(path_coords(0, 2), vec![(0, 1, true), (1, 1, true)]);
    }

    #[test]
    fn inclusion_round_trips_for_every_leaf() {
        let leaves = [(0u64, 10u64), (1, 20), (2, 30), (3, 40)];
        let (nodes, top, root) = build(&leaves);
        for (i, (_id, bal)) in leaves.iter().enumerate() {
            let path = assemble_path(i as i64, top, &nodes).unwrap();
            assert!(
                verify_inclusion(i as i64, *bal, &path, &root).unwrap(),
                "leaf {i} must verify against the root it helped build"
            );
        }
    }

    #[test]
    fn wrong_balance_is_a_real_false() {
        let leaves = [(0u64, 10u64), (1, 20), (2, 30), (3, 40)];
        let (nodes, top, root) = build(&leaves);
        let path = assemble_path(1, top, &nodes).unwrap();
        assert!(!verify_inclusion(1, 999, &path, &root).unwrap());
    }

    #[test]
    fn a_different_leafs_path_does_not_verify() {
        let leaves = [(0u64, 10u64), (1, 20), (2, 30), (3, 40)];
        let (nodes, top, root) = build(&leaves);
        // Leaf 0's path, but claim it's leaf 2 — must not resolve to the root.
        let path = assemble_path(0, top, &nodes).unwrap();
        assert!(!verify_inclusion(2, 30, &path, &root).unwrap());
    }

    #[test]
    fn missing_sibling_is_an_error_not_a_silent_false() {
        let leaves = [(0u64, 10u64), (1, 20), (2, 30), (3, 40)];
        let (mut nodes, top, _root) = build(&leaves);
        nodes.retain(|n| !(n.level == 0 && n.idx == 1)); // drop leaf 0's level-0 sibling
        assert!(assemble_path(0, top, &nodes).is_err());
    }

    #[test]
    fn invalid_root_hex_is_rejected() {
        let leaves = [(0u64, 10u64), (1, 20)];
        let (nodes, top, _root) = build(&leaves);
        let path = assemble_path(0, top, &nodes).unwrap();
        assert!(verify_inclusion(0, 10, &path, "not-a-valid-hash").is_err());
    }
}
