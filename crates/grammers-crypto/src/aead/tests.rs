// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use super::*;

#[test]
fn round_trip_encrypted_blob_with_aad() {
    let auth_key = [0x42u8; 256];
    let aad = b"dc:2";
    let sealed = seal("super-secret-keychain-key", aad, &auth_key).unwrap();
    assert!(is_encrypted(&sealed));
    assert!(
        !sealed.windows(auth_key.len()).any(|w| w == auth_key),
        "plaintext auth_key must not appear inside sealed blob"
    );

    let opened = open("super-secret-keychain-key", aad, &sealed).unwrap();
    assert_eq!(&*opened, &auth_key);
}

#[test]
fn nonces_are_unique_across_calls() {
    let payload = [7u8; 64];
    let a = seal("same-key", b"dc:1", &payload).unwrap();
    let b = seal("same-key", b"dc:1", &payload).unwrap();
    assert_ne!(a, b, "fresh random nonce must produce distinct ciphertexts");
}

#[test]
fn wrong_key_or_wrong_aad_or_tampering_fails() {
    let payload = b"secret session bytes";
    let sealed = seal("correct-key", b"dc:2", payload).unwrap();

    assert_eq!(
        open("wrong-key", b"dc:2", &sealed).unwrap_err(),
        AeadError::AeadFailed
    );
    assert_eq!(
        open("correct-key", b"dc:3", &sealed).unwrap_err(),
        AeadError::AeadFailed
    );
    assert_eq!(
        open("", b"dc:2", &sealed).unwrap_err(),
        AeadError::MissingKey
    );

    let mut tampered = sealed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert_eq!(
        open("correct-key", b"dc:2", &tampered).unwrap_err(),
        AeadError::AeadFailed
    );
}

#[test]
fn empty_key_uses_explicit_plaintext_tag_and_rotates_to_encrypted() {
    let payload = [0xABu8; 256];
    let raw = seal("", b"dc:2", &payload).unwrap();
    assert!(!is_encrypted(&raw));
    assert!(EnvelopeFormat::GRAMMERS_V1.is_plaintext(&raw));
    assert_eq!(&*open("", b"dc:2", &raw).unwrap(), &payload);

    let rotated = rotate("", "new-keychain-key", b"dc:2", &raw).unwrap();
    assert!(is_encrypted(&rotated));
    assert_eq!(
        &*open("new-keychain-key", b"dc:2", &rotated).unwrap(),
        &payload
    );

    let rotated_again = rotate("new-keychain-key", "key-v2", b"dc:2", &rotated).unwrap();
    assert_eq!(&*open("key-v2", b"dc:2", &rotated_again).unwrap(), &payload);
    assert_eq!(
        open("new-keychain-key", b"dc:2", &rotated_again).unwrap_err(),
        AeadError::AeadFailed
    );
}

#[test]
fn rejects_corrupt_or_truncated_blobs() {
    assert_eq!(
        open("k", b"a", b"short").unwrap_err(),
        AeadError::InvalidFormat
    );
    assert_eq!(
        open("k", b"a", b"BADMAGIC1234567890").unwrap_err(),
        AeadError::InvalidFormat
    );
    assert_eq!(
        open("k", b"a", b"GRMSKEY1short").unwrap_err(),
        AeadError::InvalidFormat
    );
}

#[test]
fn custom_envelope_format_isolates_domain_and_magic() {
    const CUSTOM: EnvelopeFormat = EnvelopeFormat {
        encrypted_magic: b"CUSTKEY1",
        plaintext_magic: b"CUSTRAW1",
        kdf_domain: b"custom-app:v1:",
    };
    let blob = CUSTOM.seal("secret", b"aad", b"hello").unwrap();
    assert!(CUSTOM.is_encrypted(&blob));
    assert!(!is_encrypted(&blob));
    assert_eq!(&*CUSTOM.open("secret", b"aad", &blob).unwrap(), b"hello");
    assert_eq!(
        open("secret", b"aad", &blob).unwrap_err(),
        AeadError::InvalidFormat
    );
}

#[test]
fn secret_key_debug_redacts_secret_material() {
    let key = SecretKey::new("top-secret-passphrase-999");
    let dbg = format!("{key:?}");
    assert!(dbg.contains("<redacted>"), "{dbg}");
    assert!(!dbg.contains("top-secret-passphrase-999"), "{dbg}");

    let empty = SecretKey::empty();
    assert!(empty.is_empty());
    assert_eq!(format!("{empty:?}"), "SecretKey(<empty>)");
}

#[test]
fn stretching_a_passphrase_is_argon2id() {
    let params = StretchParams {
        salt: [7; 16],
        memory_kib: 64 * 1024,
        iterations: 3,
        lanes: 1,
    };
    // From `openssl kdf ARGON2ID`.
    assert_eq!(
        SecretKey::new("passphrase")
            .stretch(&params)
            .unwrap()
            .as_str(),
        "958206948d0c818bf39a099ad79ee322dbc52954e87ac2d90a3c3130f6b2b442"
    );
    assert!(SecretKey::empty().stretch(&params).unwrap().is_empty());

    let generated = StretchParams::generate().unwrap();
    assert_ne!(generated.salt, StretchParams::generate().unwrap().salt);
    let StretchParams { salt, .. } = generated;
    assert_eq!(generated, StretchParams { salt, ..params });
}

#[test]
fn stretching_parameters_have_limits() {
    let valid = StretchParams {
        salt: [7; 16],
        memory_kib: 64,
        iterations: 1,
        lanes: 1,
    };
    let stretch = |params| SecretKey::new("passphrase").stretch(&params);
    assert!(stretch(valid.clone()).is_ok());
    for (memory_kib, iterations, lanes) in [
        (u32::MAX, 1, 1),
        (64, u32::MAX, 1),
        (64, 1, u32::MAX),
        (0, 1, 1),
        (64, 0, 1),
        (64, 1, 0),
    ] {
        let params = StretchParams {
            memory_kib,
            iterations,
            lanes,
            ..valid.clone()
        };
        assert_eq!(stretch(params), Err(AeadError::InvalidParams));
    }
}
