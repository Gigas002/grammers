// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Functions used by Telegram's [Two-Factor Authentication](https://core.telegram.org/api/srp).

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U2048, U4096};
use hmac::Hmac;
use sha2::Sha512;
use zeroize::Zeroizing;

use crate::dh::check_dh_prime;
// H(data) := sha256(data)
use crate::sha256 as h;

/// Prepare the password for sending to telegram for verification.
/// The method returns *M1* and *g_a* parameters that should be sent to Telegram
/// (without the raw password!).
///
/// The algorithm is described in <https://core.telegram.org/api/srp>.
///
/// `a` is the secret half of the exchange, such as the one of [`generate_a`]. The group formed by
/// `p` and `g` has to be checked before with [`check_p_and_g`].
///
/// Returns `None` if `p` is even, if `g_b` is not between 0 and `p`, or if any of the numbers has
/// more than 2048 bits.
pub fn calculate_2fa(
    salt1: &[u8],
    salt2: &[u8],
    p: &[u8],
    g: &i32,
    g_b: Vec<u8>,
    a: Vec<u8>,
    password: impl AsRef<[u8]>,
) -> Option<([u8; 32], [u8; 256])> {
    if [p, &g_b, &a].iter().any(|number| number.len() > 256) {
        return None;
    }

    let p_padded = pad_to_256(p);
    let p_uint = U2048::from_be_slice(&p_padded);
    let odd_p = Odd::new(p_uint).into_option()?;
    let params = FixedMontyParams::new(odd_p);

    let g_b = pad_to_256(&g_b);
    let g_b_uint = U2048::from_be_slice(&g_b);
    if g_b_uint == U2048::ZERO || g_b_uint >= p_uint {
        return None;
    }
    let a_bytes = Zeroizing::new(pad_to_256(&a));

    let g_for_hash = pad_to_256(&[*g as u8]);

    let g_b_m = FixedMontyForm::new(&g_b_uint, &params);
    let g_m = FixedMontyForm::new(&U2048::from_u32(*g as u32), &params);
    let big_a = Zeroizing::new(U2048::from_be_slice(&*a_bytes));

    // k := H(p | g)
    let k = h!(&p, &g_for_hash);
    let k_m = FixedMontyForm::new(&U2048::from_be_slice(&pad_to_256(&k)), &params);

    // g_a := pow(g, a) mod p
    let g_a: [u8; 256] = g_m.pow(&big_a).retrieve().to_be_bytes().into();

    // u := H(g_a | g_b)
    let u = h!(&g_a, &g_b);
    let u_uint = U2048::from_be_slice(&pad_to_256(&u));

    // x := PH2(password, salt1, salt2)
    let x_bytes = Zeroizing::new(ph2(&password, salt1, salt2));
    let x_uint = Zeroizing::new(U2048::from_be_slice(&pad_to_256(&*x_bytes)));

    // v := pow(g, x) mod p
    let v_m = g_m.pow(&x_uint);

    // k_v := (k * v) mod p
    let k_v_m = k_m * v_m;

    // t := (g_b - k_v) mod p (Montgomery subtraction wraps modulo p in constant time)
    let t_m = g_b_m - k_v_m;

    // s_a := pow(t, a + u * x) mod p
    // u and x are 256-bit (product <= 512 bits); a is 2048-bit; U4096 holds a + u * x without overflow.
    let u_wide = u_uint.resize::<{ U4096::LIMBS }>();
    let x_wide = Zeroizing::new(x_uint.resize::<{ U4096::LIMBS }>());
    let a_wide = Zeroizing::new(big_a.resize::<{ U4096::LIMBS }>());
    let exp = Zeroizing::new(a_wide.wrapping_add(&u_wide.wrapping_mul(&x_wide)));
    let s_a: Zeroizing<[u8; 256]> = Zeroizing::new(t_m.pow(&exp).retrieve().to_be_bytes().into());

    // k_a := H(s_a)
    let k_a = Zeroizing::new(h!(&*s_a));

    // M1 := H(H(p) xor H(g) | H(salt1) | H(salt2) | g_a | g_b | k_a)
    let h_p = h!(&p);
    let h_g = h!(&g_for_hash);
    let p_xor_g = xor(&h_p, &h_g);

    let m1 = h!(&p_xor_g, &h!(&salt1), &h!(&salt2), &g_a, &g_b, &*k_a);

    Some((m1, g_a))
}

/// Generates the secret `a` that [`calculate_2fa`] needs.
pub fn generate_a() -> Zeroizing<[u8; 256]> {
    let mut a = Zeroizing::new([0; 256]);
    getrandom::fill(&mut *a).expect("failed to generate a secure exponent");
    a
}

/// Validation for parameters required for Two-Factor authentication.
///
/// They have the same requirements as those used to generate authorization keys.
pub fn check_p_and_g(p: &[u8], g: &i32) -> bool {
    check_dh_prime(p, *g)
}

// SH(data, salt) := H(salt | data | salt)
fn sh(data: impl AsRef<[u8]>, salt: impl AsRef<[u8]>) -> [u8; 32] {
    h!(&salt, &data, &salt)
}

// PH1(password, salt1, salt2) := SH(SH(password, salt1), salt2)
fn ph1(password: impl AsRef<[u8]>, salt1: &[u8], salt2: &[u8]) -> Zeroizing<[u8; 32]> {
    let inner = Zeroizing::new(sh(password, salt1));
    Zeroizing::new(sh(inner.as_ref(), salt2))
}

// PH2(password, salt1, salt2)
//                      := SH(pbkdf2(sha512, PH1(password, salt1, salt2), salt1, 100000), salt2)
fn ph2(password: impl AsRef<[u8]>, salt1: &[u8], salt2: &[u8]) -> [u8; 32] {
    let hash1 = ph1(password, salt1, salt2);

    // 512-bit derived key
    let mut dk = Zeroizing::new([0u8; 64]);
    pbkdf2::pbkdf2::<Hmac<Sha512>>(&*hash1, salt1, 100000, &mut *dk).unwrap();

    sh(dk.as_ref(), salt2)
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
