//! Inclusion-path assembly + verification, built on the shared `solvent_crypto`.
//!
//! The path itself is pure index arithmetic over the stored Merkle nodes — no
//! hashing happens during assembly. Verification uses `solvent_crypto`'s
//! `root_from_path`, which is the EXACT Poseidon2 the on-chain contract runs in
//! `check_inclusion`. So recomputing against the on-chain attestation root (which
//! the indexer mirrors from the chain) yields the same verdict the contract would.

use solvent_crypto::{root_from_path, Node, Poseidon2, PathStep};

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
        path.push(PathStep {
            sibling_hash: parse_hash(&node.hash)?,
            sibling_sum: node.subtree_sum as u64,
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
