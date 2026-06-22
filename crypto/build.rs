//! Extracts the Poseidon2-over-BN254 round constants and internal-matrix
//! diagonal from the `zkhash` reference instance (`POSEIDON2_BN256_PARAMS`,
//! t=3, d=5, R_F=8, R_P=56) and emits them as byte-array constants. This keeps
//! the numeric parameters delegated to a published reference rather than
//! hand-transcribed, while letting the runtime crate stay no_std.

use ark_ff::{BigInteger, PrimeField};
use std::{env, fs, path::Path};
use zkhash::poseidon2::poseidon2_instance_bn256::{MAT_DIAG3_M_1, RC3};

fn be<F: PrimeField>(el: &F) -> [u8; 32] {
    let v = el.into_bigint().to_bytes_be();
    let mut o = [0u8; 32];
    o[32 - v.len()..].copy_from_slice(&v);
    o
}

fn lit(b: &[u8; 32]) -> String {
    let mut s = String::from("[");
    for (i, x) in b.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&x.to_string());
    }
    s.push(']');
    s
}

fn main() {
    let rounds = RC3.len();
    let mut out = String::new();
    out.push_str(&format!("pub const ROUNDS: usize = {rounds};\n"));
    out.push_str("pub const ROUNDS_F_BEGIN: usize = 4;\n");
    out.push_str("pub const ROUNDS_P: usize = 56;\n");

    out.push_str(&format!("pub static RC: [[[u8; 32]; 3]; {rounds}] = [\n"));
    for row in RC3.iter() {
        out.push_str("  [");
        out.push_str(&lit(&be(&row[0])));
        out.push(',');
        out.push_str(&lit(&be(&row[1])));
        out.push(',');
        out.push_str(&lit(&be(&row[2])));
        out.push_str("],\n");
    }
    out.push_str("];\n");

    out.push_str("pub static MAT_DIAG_M1: [[u8; 32]; 3] = [");
    out.push_str(&lit(&be(&MAT_DIAG3_M_1[0])));
    out.push(',');
    out.push_str(&lit(&be(&MAT_DIAG3_M_1[1])));
    out.push(',');
    out.push_str(&lit(&be(&MAT_DIAG3_M_1[2])));
    out.push_str("];\n");

    let dest = Path::new(&env::var("OUT_DIR").unwrap()).join("poseidon2_constants.rs");
    fs::write(dest, out).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
