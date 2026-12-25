// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Functions used by Telegram's [Two-Factor Authentication](https://core.telegram.org/api/srp).

use glass_pumpkin::safe_prime;
use hmac::Hmac;
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::ops::euclid::Euclid;
use sha2::Sha512;

// H(data) := sha256(data)
use crate::sha256 as h;

/// Prepare the password for sending to telegram for verification.
/// The method returns *M1* and *g_a* parameters that should be sent to Telegram
/// (without the raw password!).
///
/// The algorithm is described in <https://core.telegram.org/api/srp>.
pub fn calculate_2fa(
    salt1: &[u8],
    salt2: &[u8],
    p: &[u8],
    g: &i32,
    g_b: Vec<u8>,
    a: Vec<u8>,
    password: impl AsRef<[u8]>,
) -> ([u8; 32], [u8; 256]) {
    // Prepare our parameters
    let big_p = BigInt::from_bytes_be(Sign::Plus, p);

    let g_b = pad_to_256(&g_b);
    let a = pad_to_256(&a);

    let g_for_hash = vec![*g as u8];
    let g_for_hash = pad_to_256(&g_for_hash);

    let big_g_b = BigInt::from_bytes_be(Sign::Plus, &g_b);

    let big_g = BigInt::from(*g as u32);
    let big_a = BigInt::from_bytes_be(Sign::Plus, &a);

    // k := H(p | g)
    let k = h!(&p, &g_for_hash);
    let big_k = BigInt::from_bytes_be(Sign::Plus, &k);

    // g_a := pow(g, a) mod p
    let g_a = big_g.modpow(&big_a, &big_p);
    let g_a = pad_to_256(&g_a.to_bytes_be().1);

    // u := H(g_a | g_b)
    let u = h!(&g_a, &g_b);
    let u = BigInt::from_bytes_be(Sign::Plus, &u);

    // x := PH2(password, salt1, salt2)
    let x = ph2(&password, salt1, salt2);
    let x = BigInt::from_bytes_be(Sign::Plus, &x);

    // v := pow(g, x) mod p
    let big_v = big_g.modpow(&x, &big_p);

    // k_v := (k * v) mod p
    let k_v = (big_k * big_v) % &big_p;

    // t := (g_b - k_v) mod p (positive modulo, if the result is negative increment by p)
    let big_t = (big_g_b - k_v).rem_euclid(&big_p);

    // s_a := pow(t, a + u * x) mod p
    let first = u * x;
    let second = big_a + first;
    let big_s_a = big_t.modpow(&second, &big_p);

    // k_a := H(s_a)
    let k_a = h!(&pad_to_256(&big_s_a.to_bytes_be().1));

    // M1 := H(H(p) xor H(g) | H(salt1) | H(salt2) | g_a | g_b | k_a)
    let h_p = h!(&p);
    let h_g = h!(&g_for_hash);

    let p_xor_g = xor(&h_p, &h_g);

    let m1 = h!(&p_xor_g, &h!(&salt1), &h!(&salt2), &g_a, &g_b, &k_a);

    (m1, g_a)
}

/// Validation for parameters required for Two-Factor authentication.
pub fn check_p_and_g(p: &[u8], g: &i32) -> bool {
    if !check_p_len(p) {
        return false;
    }

    check_p_prime_and_subgroup(p, g)
}

fn check_p_prime_and_subgroup(p: &[u8], g: &i32) -> bool {
    let p = &BigUint::from_bytes_be(p);

    // `safe_prime::check` returns an error when operating-system randomness is unavailable.
    if !safe_prime::check(p).unwrap() {
        return false;
    }

    match g {
        2 => p % 8u8 == BigUint::from(7u8),
        3 => p % 3u8 == BigUint::from(2u8),
        4 => true,
        5 => {
            let mod_value = p % 5u8;
            mod_value == BigUint::from(1u8) || mod_value == BigUint::from(4u8)
        }
        6 => {
            let mod_value = p % 24u8;
            mod_value == BigUint::from(19u8) || mod_value == BigUint::from(23u8)
        }
        7 => {
            let mod_value = p % 7u8;
            mod_value == BigUint::from(3u8)
                || mod_value == BigUint::from(5u8)
                || mod_value == BigUint::from(6u8)
        }
        _ => panic!("Unexpected g parameter"),
    }
}

fn check_p_len(p: &[u8]) -> bool {
    p.len() == 256
}

// SH(data, salt) := H(salt | data | salt)
fn sh(data: impl AsRef<[u8]>, salt: impl AsRef<[u8]>) -> [u8; 32] {
    h!(&salt, &data, &salt)
}

// PH1(password, salt1, salt2) := SH(SH(password, salt1), salt2)
fn ph1(password: impl AsRef<[u8]>, salt1: &[u8], salt2: &[u8]) -> [u8; 32] {
    sh(sh(password, salt1), salt2)
}

// PH2(password, salt1, salt2)
//                      := SH(pbkdf2(sha512, PH1(password, salt1, salt2), salt1, 100000), salt2)
fn ph2(password: impl AsRef<[u8]>, salt1: &[u8], salt2: &[u8]) -> [u8; 32] {
    let hash1 = ph1(password, salt1, salt2);

    // 512-bit derived key
    let mut dk = [0u8; 64];
    pbkdf2::pbkdf2::<Hmac<Sha512>>(&hash1, salt1, 100000, &mut dk).unwrap();

    sh(dk, salt2)
}

fn xor(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut out = [0; 32];
    out.iter_mut().enumerate().for_each(|(i, o)| {
        *o = left[i] ^ right[i];
    });
    out
}

fn pad_to_256(data: &[u8]) -> [u8; 256] {
    let mut out = [0; 256];
    out[256 - data.len()..].copy_from_slice(data);
    out
}

#[cfg(test)]
mod tests;
