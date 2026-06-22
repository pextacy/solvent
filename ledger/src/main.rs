//! Customer ledger generator.
//!
//! The customer ledger is GENERATED, not drawn from real customers. Generation
//! is deterministic: a fixed `--seed` and `--count` always produce the same
//! ledger, and therefore the same commitment root. Each row is
//! `customer_id,balance` with a non-negative integer balance.
//!
//! Method: a SplitMix64 PRNG seeded by `--seed` produces each balance in
//! `[0, 1_000_000]`; the customer id is the row index. No real customer data is
//! involved. See `ledger/README.md`.

use std::env;

/// Deterministic, seedable PRNG. Chosen so the generated ledger is reproducible
/// without any wall-clock or OS entropy.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn arg(args: &[String], key: &str) -> Option<u64> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let count = arg(&args, "--count").unwrap_or(100);
    let seed = arg(&args, "--seed").unwrap_or(1);

    let mut rng = SplitMix64(seed);
    println!("customer_id,balance");
    for i in 0..count {
        let balance = rng.next() % 1_000_001; // non-negative, in [0, 1_000_000]
        println!("cust-{:08},{}", i, balance);
    }
}
