//! Reserve-control signer — a tiny operator helper.
//!
//! Signs a reserve-control challenge with a Stellar account secret seed (`S...`)
//! and prints the hex ed25519 signature to submit to
//! `POST /v1/custodians/:slug/reserve-accounts/:account/control`.
//!
//! Usage:
//!   reserve-sign <S-secret-seed> <challenge-string>
//!
//! The challenge string is exactly what
//! `GET /v1/custodians/:slug/reserve-accounts/:account/control-challenge`
//! returns. Run this OFFLINE — the secret seed never leaves the operator's
//! machine; only the resulting signature is sent to the backend.

use ed25519_dalek::{Signer, SigningKey};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: reserve-sign <S-secret-seed> <challenge-string>");
        std::process::exit(2);
    }
    let secret = args[1].trim();
    let challenge = &args[2];

    let seed = match stellar_strkey::ed25519::PrivateKey::from_string(secret) {
        Ok(p) => p.0,
        Err(e) => {
            eprintln!("invalid Stellar secret seed (expected S...): {e}");
            std::process::exit(1);
        }
    };
    let sk = SigningKey::from_bytes(&seed);
    let account = stellar_strkey::ed25519::PublicKey(sk.verifying_key().to_bytes()).to_string();
    let sig = sk.sign(challenge.as_bytes());

    eprintln!("account (G...): {account}");
    eprintln!("challenge:      {challenge}");
    // The hex signature goes to the control endpoint; stdout-only so it pipes.
    println!("{}", hex::encode(sig.to_bytes()));
}
