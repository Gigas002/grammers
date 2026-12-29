// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! What connections that imitate TLS need, such as the ones to some MTProto proxies.
//!
//! The keys are only there to look like the ones of a browser. Nothing is encrypted with them, so
//! nobody has to know the secret ones, and calculating them doesn't take a constant time.

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U256};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// 2^255 - 19
const PRIME: U256 =
    U256::from_be_hex("7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed");

/// The coefficients of a public key of ML-KEM-768, and the limit of each one.
const ML_KEM_768_COEFFICIENTS: usize = 768;
const ML_KEM_PRIME: u32 = 3329;

/// The size of a public key of ML-KEM-768.
pub const ML_KEM_768_KEY_LEN: usize = ML_KEM_768_COEFFICIENTS * 3 / 2 + 32;

/// Computes `HMAC-SHA256` over the concatenation of `parts`.
pub fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    new_hmac(key, parts).finalize().into_bytes().into()
}

/// Whether `hash` is the `HMAC-SHA256` of the concatenation of `parts`, in constant time.
#[must_use]
pub fn is_hmac_sha256(key: &[u8], parts: &[&[u8]], hash: &[u8; 32]) -> bool {
    new_hmac(key, parts).verify(hash.into()).is_ok()
}

fn new_hmac(key: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut hmac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any size");
    for part in parts {
        hmac.update(part);
    }
    hmac
}

/// Generates a public key of X25519.
pub fn generate_x25519_key() -> [u8; 32] {
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).expect("failed to generate a key");
    x25519_public_key(secret)
}

/// Generates what can't be told apart from a public key of ML-KEM-768.
pub fn generate_ml_kem_768_key() -> [u8; ML_KEM_768_KEY_LEN] {
    let mut key = [0; ML_KEM_768_KEY_LEN];
    let coefficient = || getrandom::u32().expect("failed to generate a key") % ML_KEM_PRIME;
    let (coefficients, seed) = key.split_at_mut(ML_KEM_768_COEFFICIENTS * 3 / 2);
    for bytes in coefficients.as_chunks_mut::<3>().0 {
        let pair = coefficient() | coefficient() << 12;
        bytes.copy_from_slice(&pair.to_le_bytes()[..3]);
    }
    getrandom::fill(seed).expect("failed to generate a key");
    key
}

/// The function of [RFC 7748] with the base point.
///
/// [RFC 7748]: https://www.rfc-editor.org/rfc/rfc7748#section-5
fn x25519_public_key(mut secret: [u8; 32]) -> [u8; 32] {
    secret[0] &= 248;
    secret[31] &= 127;
    secret[31] |= 64;

    let params = FixedMontyParams::new(Odd::new(PRIME).expect("the prime is odd"));
    let number = |n: u32| FixedMontyForm::new(&U256::from_u32(n), &params);
    let base = number(9);
    let a24 = number(121_665);
    let (mut x2, mut z2) = (number(1), number(0));
    let (mut x3, mut z3) = (base, number(1));
    let mut swapped = false;
    for i in (0..255).rev() {
        let bit = secret[i / 8] >> (i % 8) & 1 == 1;
        if bit != swapped {
            std::mem::swap(&mut x2, &mut x3);
            std::mem::swap(&mut z2, &mut z3);
        }
        swapped = bit;

        let (a, b) = (x2 + z2, x2 - z2);
        let (aa, bb) = (a.square(), b.square());
        let e = aa - bb;
        let (da, cb) = ((x3 - z3) * a, (x3 + z3) * b);
        x3 = (da + cb).square();
        z3 = base * (da - cb).square();
        x2 = aa * bb;
        z2 = e * (aa + a24 * e);
    }
    if swapped {
        (x2, z2) = (x3, z3);
    }

    let inverse = z2.pow(&PRIME.wrapping_sub(&U256::from_u32(2)));
    (x2 * inverse).retrieve().to_le_bytes().into()
}

#[cfg(test)]
mod tests;
