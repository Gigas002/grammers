// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use sha2::{Digest, Sha256};

use super::*;

fn hash_block(offset: i64, data: &[u8]) -> CdnFileHash {
    CdnFileHash {
        offset,
        limit: data.len() as i32,
        hash: Sha256::digest(data).into(),
    }
}

#[test]
fn aes_ctr_offset_decryption_matches_contiguous_stream() {
    let key = [0x11u8; 32];
    let iv = [0x22u8; 16];
    let plaintext: Vec<u8> = (0..4096usize).map(|i| (i % 251) as u8).collect();

    // Encrypt whole stream starting at offset 0.
    let mut ciphertext = plaintext.clone();
    decrypt_cdn_chunk(&key, &iv, 0, &mut ciphertext).unwrap();
    assert_ne!(ciphertext, plaintext);

    // Decrypt second half independently at offset 2048 (128 AES blocks).
    let mut second_half = ciphertext[2048..].to_vec();
    decrypt_cdn_chunk(&key, &iv, 2048, &mut second_half).unwrap();
    assert_eq!(second_half, plaintext[2048..]);
}

// The number of the block was added to the initialization vector, but it has to replace its last 4
// bytes. Any file with something else in them failed its verification.
#[test]
fn block_number_replaces_the_end_of_the_iv() {
    let key = [0x11; 32];
    // From `openssl enc -aes-256-ctr`, with vectors that end in 0 and 128.
    for (offset, keystream) in [
        (0, 0xf7556807e4dff9824680f697d02a8e3d_u128),
        (2048, 0x4a8cd2422754b5e6da53ae165ba71357),
    ] {
        for end in [0, 1, u32::MAX] {
            let mut iv = [0x22; 16];
            iv[12..].copy_from_slice(&end.to_be_bytes());
            let mut data = [0; 16];
            decrypt_cdn_chunk(&key, &iv, offset, &mut data).unwrap();
            assert_eq!(data, keystream.to_be_bytes(), "at {offset} with {end}");
        }
    }

    let too_large = 16 << 32;
    assert_eq!(
        decrypt_cdn_chunk(&key, &[0; 16], too_large, &mut []),
        Err(CdnError::UnalignedOffset(too_large))
    );
}

#[test]
fn decrypt_and_verify_passes_for_valid_multi_block_chunk() {
    let key = [0x33u8; 32];
    let iv = [0x44u8; 16];
    let block_a = vec![0xAAu8; 128];
    let block_b = vec![0xBBu8; 96];
    let mut plaintext = Vec::new();
    plaintext.extend_from_slice(&block_a);
    plaintext.extend_from_slice(&block_b);

    let hashes = vec![hash_block(1024, &block_a), hash_block(1024 + 128, &block_b)];

    let mut wire = plaintext.clone();
    decrypt_cdn_chunk(&key, &iv, 1024, &mut wire).unwrap();

    decrypt_and_verify_cdn_chunk(&key, &iv, 1024, &mut wire, &hashes).unwrap();
    assert_eq!(wire, plaintext);
}

#[test]
fn rejects_tampered_bytes_truncated_chunks_missing_hashes_and_bad_offsets() {
    let key = [0x55u8; 32];
    let iv = [0x66u8; 16];
    let plaintext = vec![0x77u8; 256];
    let hashes = vec![hash_block(0, &plaintext)];

    // 1. Single-bit tamper must fail with HashMismatch and wipe buffer.
    let mut tampered = plaintext.clone();
    decrypt_cdn_chunk(&key, &iv, 0, &mut tampered).unwrap();
    tampered[42] ^= 0x01;
    assert_eq!(
        decrypt_and_verify_cdn_chunk(&key, &iv, 0, &mut tampered, &hashes).unwrap_err(),
        CdnError::HashMismatch { offset: 0 }
    );
    assert!(
        tampered.iter().all(|&b| b == 0),
        "unverified plaintext must be wiped"
    );

    // 2. Truncated chunk fails with TruncatedChunk.
    let mut truncated = plaintext[..200].to_vec();
    decrypt_cdn_chunk(&key, &iv, 0, &mut truncated).unwrap();
    assert_eq!(
        decrypt_and_verify_cdn_chunk(&key, &iv, 0, &mut truncated, &hashes).unwrap_err(),
        CdnError::TruncatedChunk {
            offset: 0,
            expected: 256,
            actual: 200,
        }
    );

    // 3. Missing hash fails with MissingHash.
    let mut missing = plaintext.clone();
    decrypt_cdn_chunk(&key, &iv, 0, &mut missing).unwrap();
    assert_eq!(
        decrypt_and_verify_cdn_chunk(&key, &iv, 0, &mut missing, &[]).unwrap_err(),
        CdnError::MissingHash { offset: 0 }
    );

    // 4. Unaligned offset / invalid key / invalid IV rejected.
    let mut buf = [0u8; 16];
    assert_eq!(
        decrypt_cdn_chunk(&key, &iv, 8, &mut buf).unwrap_err(),
        CdnError::UnalignedOffset(8)
    );
    assert_eq!(
        decrypt_cdn_chunk(&[0u8; 16], &iv, 0, &mut buf).unwrap_err(),
        CdnError::InvalidKeyLength(16)
    );
    assert_eq!(
        decrypt_cdn_chunk(&key, &[0u8; 12], 0, &mut buf).unwrap_err(),
        CdnError::InvalidIvLength(12)
    );
}
