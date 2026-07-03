//! Reserve-account control proofs.
//!
//! Observing that a `G...` address holds a balance proves nothing about who
//! controls it — the single sharpest critique of every proof-of-reserves scheme
//! (Vitalik's "proof of solvency", Provisions): reserves can be a borrowed or
//! merely-observed address. This module closes that for the *key-control* half:
//! the custodian signs a challenge bound to (custodian, account, sequence) with
//! the reserve account's secret key, and we verify the ed25519 signature against
//! the public key the Stellar strkey decodes to. A valid signature proves the
//! custodian held the account's signing key at that sequence.
//!
//! What this does NOT prove: exclusive control (multi-sig / shared keys) or that
//! the funds were not transiently borrowed for the snapshot. Those remain
//! documented limitations; this is a concrete, verifiable strengthening, not a
//! complete solution.

use anyhow::{anyhow, Context, Result};
use ed25519_dalek::{Signature, VerifyingKey};

/// The exact message a reserve account must sign to prove control, bound to the
/// custodian, the account, and a ledger sequence so a signature cannot be
/// replayed for a different account/custodian or reused indefinitely. The
/// operator reproduces this string verbatim and signs it with the account key.
pub fn control_challenge(slug: &str, account: &str, sequence: u32) -> String {
    format!("solvent-reserve-control|v1|{slug}|{account}|{sequence}")
}

/// Decode a Stellar account strkey (`G...`) into its 32-byte ed25519 public key.
fn account_public_key(account: &str) -> Result<VerifyingKey> {
    let pk = stellar_strkey::ed25519::PublicKey::from_string(account)
        .map_err(|e| anyhow!("invalid Stellar account strkey {account}: {e}"))?;
    VerifyingKey::from_bytes(&pk.0).context("reserve account key is not a valid ed25519 point")
}

/// Verify that `signature_hex` is a valid signature, by the key behind `account`,
/// over the control challenge for `(slug, account, sequence)`.
///
/// `signature_hex` is the 64-byte ed25519 signature, hex-encoded (matching how
/// the rest of the service encodes binary). Returns `Ok(true)` only on a valid
/// signature; a malformed signature/key is an `Err`, a wrong signature is
/// `Ok(false)`.
pub fn verify_reserve_control(
    slug: &str,
    account: &str,
    sequence: u32,
    signature_hex: &str,
) -> Result<bool> {
    let key = account_public_key(account)?;
    let sig_bytes =
        hex::decode(signature_hex.trim()).context("reserve-control signature is not valid hex")?;
    let sig_arr: [u8; 64] = sig_bytes.as_slice().try_into().map_err(|_| {
        anyhow!(
            "ed25519 signature must be 64 bytes, got {}",
            sig_bytes.len()
        )
    })?;
    let sig = Signature::from_bytes(&sig_arr);
    let msg = control_challenge(slug, account, sequence);
    Ok(key.verify_strict(msg.as_bytes(), &sig).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// Build a deterministic keypair and its Stellar `G...` address.
    fn keypair(seed: u8) -> (SigningKey, String) {
        let sk = SigningKey::from_bytes(&[seed; 32]);
        let account = stellar_strkey::ed25519::PublicKey(sk.verifying_key().to_bytes()).to_string();
        (sk, account)
    }

    #[test]
    fn challenge_binds_all_three_fields() {
        let a = control_challenge("acme", "GABC", 100);
        assert!(a.contains("acme") && a.contains("GABC") && a.contains("100"));
        // Different account/custodian/sequence → different challenge.
        assert_ne!(a, control_challenge("acme2", "GABC", 100));
        assert_ne!(a, control_challenge("acme", "GABD", 100));
        assert_ne!(a, control_challenge("acme", "GABC", 101));
    }

    #[test]
    fn valid_signature_verifies() {
        let (sk, account) = keypair(7);
        let msg = control_challenge("acme", &account, 4242);
        let sig = sk.sign(msg.as_bytes());
        assert!(
            verify_reserve_control("acme", &account, 4242, &hex::encode(sig.to_bytes())).unwrap()
        );
    }

    #[test]
    fn wrong_sequence_does_not_verify() {
        let (sk, account) = keypair(9);
        let sig = sk.sign(control_challenge("acme", &account, 1).as_bytes());
        // Signature is over sequence 1; verifying at 2 must fail (replay/freshness).
        assert!(
            !verify_reserve_control("acme", &account, 2, &hex::encode(sig.to_bytes())).unwrap()
        );
    }

    #[test]
    fn signature_from_another_key_does_not_verify() {
        let (sk_other, _) = keypair(1);
        let (_, account) = keypair(2);
        // Sign the right challenge but with the WRONG key (a borrowed/observed
        // address the custodian does not actually control).
        let sig = sk_other.sign(control_challenge("acme", &account, 5).as_bytes());
        assert!(
            !verify_reserve_control("acme", &account, 5, &hex::encode(sig.to_bytes())).unwrap()
        );
    }

    /// Exercises the exact path the `reserve_sign` helper uses: encode a seed as a
    /// Stellar `S...` secret strkey, decode it back, sign the challenge, and verify
    /// — proving the operator signer and the backend verifier agree end to end.
    #[test]
    fn s_strkey_seed_roundtrip_matches_verifier() {
        let seed = [42u8; 32];
        let s_strkey = stellar_strkey::ed25519::PrivateKey(seed).to_string();
        assert!(s_strkey.starts_with('S'));

        // Decode S-strkey exactly as reserve_sign does, then sign.
        let decoded = stellar_strkey::ed25519::PrivateKey::from_string(&s_strkey).unwrap();
        let sk = SigningKey::from_bytes(&decoded.0);
        let account = stellar_strkey::ed25519::PublicKey(sk.verifying_key().to_bytes()).to_string();
        let challenge = control_challenge("acme", &account, 777);
        let sig = sk.sign(challenge.as_bytes());

        assert!(
            verify_reserve_control("acme", &account, 777, &hex::encode(sig.to_bytes())).unwrap()
        );
    }

    #[test]
    fn malformed_inputs_error() {
        let (_, account) = keypair(3);
        assert!(verify_reserve_control("acme", &account, 1, "zznothex").is_err());
        assert!(verify_reserve_control("acme", &account, 1, "abcd").is_err()); // not 64 bytes
        assert!(verify_reserve_control("acme", "not-a-strkey", 1, &"00".repeat(64)).is_err());
    }
}
