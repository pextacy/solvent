//! API-key generation and hashing.
//!
//! A token is shown to the operator exactly once at creation. Only its SHA-256
//! hash is stored, so a database compromise does not expose usable keys. The
//! recognized scopes gate what a key may do.

use rand::RngCore;
use sha2::{Digest, Sha256};

/// Token prefix so keys are recognizable in logs and UIs.
const TOKEN_PREFIX: &str = "solv_";

/// Recognized scopes, widest first. `admin` implies `operator` implies `read`.
pub const SCOPE_READ: &str = "read";
pub const SCOPE_OPERATOR: &str = "operator";
pub const SCOPE_ADMIN: &str = "admin";

pub fn is_valid_scope(s: &str) -> bool {
    matches!(s, SCOPE_READ | SCOPE_OPERATOR | SCOPE_ADMIN)
}

/// Does `held` satisfy `required`, honoring the admin>operator>read hierarchy?
pub fn scope_satisfies(held: &[String], required: &str) -> bool {
    let rank = |s: &str| match s {
        SCOPE_ADMIN => 3,
        SCOPE_OPERATOR => 2,
        SCOPE_READ => 1,
        _ => 0,
    };
    let need = rank(required);
    held.iter().any(|h| rank(h) >= need)
}

/// A freshly generated key: the raw token (return once to the caller) plus the
/// derived hash and display prefix to persist.
pub struct GeneratedKey {
    pub token: String,
    pub key_hash: String,
    pub key_prefix: String,
}

/// Generate a new random API key.
pub fn generate() -> GeneratedKey {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let token = format!("{TOKEN_PREFIX}{}", hex::encode(bytes));
    let key_hash = hash(&token);
    // First 12 chars of the random part, enough to recognize without revealing.
    let key_prefix = token.chars().take(TOKEN_PREFIX.len() + 8).collect();
    GeneratedKey {
        token,
        key_hash,
        key_prefix,
    }
}

/// SHA-256 hex of a token, used both at creation and on every authenticated call.
pub fn hash(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

/// Constant-time equality for two SHA-256 hex digests. Both inputs are outputs of
/// [`hash`] (always 64 hex chars), so the length check leaks nothing. Avoids the
/// first-differing-byte early exit of `String == String` on the admin-secret path.
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
