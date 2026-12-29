// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Constant-time 2048-bit Diffie-Hellman helpers for MTProto auth-key generation.

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Limb, NonZero, Odd, U2048};
use crypto_primes::{Flavor, is_prime};
use zeroize::Zeroizing;

/// The prime that Telegram uses, already known to be safe.
///
/// Proving it again would take 42 ms for every new authorization key and password.
const KNOWN_PRIME: U2048 = U2048::from_be_hex(concat!(
    "c71caeb9c6b1c9048e6c522f70f13f73980d40238e3e21c14934d037563d930f",
    "48198a0aa7c14058229493d22530f4dbfa336f6e0ac925139543aed44cce7c37",
    "20fd51f69458705ac68cd4fe6b6b13abdc9746512969328454f18faf8c595f64",
    "2477fe96bb2a941d5bcd1d4ac8cc49880708fa9b378e3c4f3a9060bee67cf9a4",
    "a4a695811051907e162753b56b0f6b410dba74d8a84b2a14b3144e0ef1284754",
    "fd17ed950d5965b4b9dd46582db1178d169c6bc465b0d6ff9ca3928fef5b9ae4",
    "e418fc15e83ebea0f87fa9ff5eed70050ded2849f47bf959d956850ce929851f",
    "0d8115f635b105ee2e4e15d04b2454bf6f4fadf034b10403119cd8e3b92fcc5b"
));

/// Validates that `dh_prime` is a 2048-bit safe prime matching Telegram's
/// subgroup conditions for generator `g`.
pub fn check_dh_prime(dh_prime: &[u8], g: i32) -> bool {
    if dh_prime.len() != 256 {
        return false;
    }
    let p = U2048::from_be_slice(dh_prime);
    // 2^2047 < p < 2^2048
    if p.bit_width_vartime() != 2048 {
        return false;
    }

    check_group(&p, g)
}

/// Whether `p` is a safe prime and `g` generates its subgroup of prime order.
fn check_group(p: &U2048, g: i32) -> bool {
    let rem = |m: u32| p.rem_limb(NonZero::new(Limb::from_u32(m)).unwrap()).0;
    let valid = match g {
        2 => rem(8) == 7,
        3 => rem(3) == 2,
        4 => true,
        5 => matches!(rem(5), 1 | 4),
        6 => matches!(rem(24), 19 | 23),
        7 => matches!(rem(7), 3 | 5 | 6),
        _ => return false,
    };
    if !valid {
        return false;
    }

    *p == KNOWN_PRIME || is_prime(Flavor::Safe, p)
}

/// Computes `base^exp mod prime` in constant time using Montgomery arithmetic,
/// returning a zeroizing 256-byte big-endian result.
pub fn modpow(base: &[u8], exp: &[u8; 256], prime: &[u8; 256]) -> Option<Zeroizing<[u8; 256]>> {
    if base.len() > 256 {
        return None;
    }
    let mut base_padded = [0u8; 256];
    base_padded[256 - base.len()..].copy_from_slice(base);
    let p = U2048::from_be_slice(prime);
    let odd_p = Odd::new(p).into_option()?;
    let params = FixedMontyParams::new(odd_p);
    let b = U2048::from_be_slice(&base_padded);
    let e = Zeroizing::new(U2048::from_be_slice(exp));
    let out = Zeroizing::new(FixedMontyForm::new(&b, &params).pow(&e).retrieve());
    Some(Zeroizing::new(out.to_be_bytes().into()))
}

/// Computes `g^exp mod prime` for small generator `g` in constant time.
pub fn modpow_u32(g: u32, exp: &[u8; 256], prime: &[u8; 256]) -> Option<[u8; 256]> {
    let p = U2048::from_be_slice(prime);
    let odd_p = Odd::new(p).into_option()?;
    let params = FixedMontyParams::new(odd_p);
    let base = U2048::from_u32(g);
    let e = Zeroizing::new(U2048::from_be_slice(exp));
    let out = FixedMontyForm::new(&base, &params).pow(&e).retrieve();
    Some(out.to_be_bytes().into())
}

/// Verifies Telegram's recommended safety range:
/// `2^(2048 - 64) < value < prime - 2^(2048 - 64)`.
pub fn check_g_in_safety_range(value: &[u8], prime: &[u8; 256]) -> bool {
    if value.is_empty() || value.len() > 256 {
        return false;
    }
    let mut padded = [0u8; 256];
    padded[256 - value.len()..].copy_from_slice(value);
    let val = U2048::from_be_slice(&padded);
    let p = U2048::from_be_slice(prime);
    let safety = U2048::ONE.shl_vartime(2048 - 64);
    if p <= safety {
        return false;
    }
    let high = p.wrapping_sub(&safety);
    val > safety && val < high
}

#[cfg(test)]
mod tests;
