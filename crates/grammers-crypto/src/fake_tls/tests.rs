// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use super::*;
use crate::hex::opt_from_hex;

fn bytes(hex: &str) -> [u8; 32] {
    opt_from_hex(hex).unwrap().try_into().unwrap()
}

// The ones of RFC 7748, section 6.1.
#[test]
fn x25519_public_keys_are_known() {
    for (secret, public) in [
        (
            "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
            "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a",
        ),
        (
            "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb",
            "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f",
        ),
    ] {
        assert_eq!(x25519_public_key(bytes(secret)), bytes(public));
    }
    assert_ne!(generate_x25519_key(), generate_x25519_key());
}

// The second one of RFC 4231, section 4.3.
#[test]
fn hmac_sha256_is_known() {
    let hash = bytes("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    let parts: [&[u8]; 2] = [b"what do ya want ", b"for nothing?"];
    assert_eq!(hmac_sha256(b"Jefe", &parts), hash);
    assert!(is_hmac_sha256(b"Jefe", &parts, &hash));
    assert!(!is_hmac_sha256(b"jefe", &parts, &hash));
    assert!(!is_hmac_sha256(b"Jefe", &parts[..1], &hash));
}

#[test]
fn ml_kem_768_keys_have_valid_coefficients() {
    let key = generate_ml_kem_768_key();
    assert_eq!(key.len(), 1184);
    let coefficients: Vec<_> = key[..1152]
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|&[a, b, c]| {
            let (a, b, c) = (u32::from(a), u32::from(b), u32::from(c));
            [a | (b & 15) << 8, b >> 4 | c << 4]
        })
        .collect();
    assert_eq!(coefficients.len(), 768);
    assert!(coefficients.iter().all(|&coefficient| coefficient < 3329));
    // All the bits are used.
    assert!(coefficients.iter().any(|&coefficient| coefficient >= 2048));
    assert_ne!(key, generate_ml_kem_768_key());
}
