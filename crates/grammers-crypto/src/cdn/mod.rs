// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! MTProto Security Guideline S6 primitives for Telegram CDN file downloads:
//! AES-256-CTR offset decryption and mandatory SHA-256 block verification.

use std::fmt;

use aes::Aes256;
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

/// Expected AES-256 key length for CDN file encryption.
pub const CDN_KEY_LEN: usize = 32;
/// Expected AES-CTR IV length for CDN file encryption.
pub const CDN_IV_LEN: usize = 16;
/// Expected SHA-256 digest length in `FileHash`.
pub const CDN_HASH_LEN: usize = 32;

/// A single verified block hash returned by Telegram (`FileHash`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CdnFileHash {
    /// Starting byte offset of the hashed block inside the file.
    pub offset: i64,
    /// Exact byte length of the hashed block.
    pub limit: i32,
    /// Expected SHA-256 digest of the plaintext block bytes.
    pub hash: [u8; CDN_HASH_LEN],
}

/// Errors produced during CDN chunk decryption or SHA-256 verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CdnError {
    /// Chunk byte offset was negative, not aligned to the 16-byte AES block size, or too large
    /// for the number of its block to fit in 4 bytes.
    UnalignedOffset(i64),
    /// `encryption_key` length was not 32 bytes.
    InvalidKeyLength(usize),
    /// `encryption_iv` length was not 16 bytes.
    InvalidIvLength(usize),
    /// A `FileHash` entry had a digest length other than 32 bytes.
    InvalidHashLength(usize),
    /// No `FileHash` covered the requested plaintext offset.
    MissingHash { offset: i64 },
    /// Plaintext chunk was shorter than required by the matching `FileHash.limit`.
    TruncatedChunk {
        offset: i64,
        expected: usize,
        actual: usize,
    },
    /// Computed SHA-256 digest did not match Telegram's `FileHash.hash`.
    HashMismatch { offset: i64 },
}

impl std::error::Error for CdnError {}

impl fmt::Display for CdnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnalignedOffset(offset) => {
                write!(
                    f,
                    "CDN chunk offset {offset} must be non-negative, 16-byte aligned and below 64 GiB"
                )
            }
            Self::InvalidKeyLength(len) => {
                write!(f, "invalid CDN AES-256 key length: expected 32, got {len}")
            }
            Self::InvalidIvLength(len) => {
                write!(f, "invalid CDN AES-CTR IV length: expected 16, got {len}")
            }
            Self::InvalidHashLength(len) => {
                write!(f, "invalid CDN SHA-256 hash length: expected 32, got {len}")
            }
            Self::MissingHash { offset } => {
                write!(f, "missing CDN SHA-256 hash covering offset {offset}")
            }
            Self::TruncatedChunk {
                offset,
                expected,
                actual,
            } => write!(
                f,
                "truncated CDN chunk at offset {offset}: expected {expected} bytes, got {actual}"
            ),
            Self::HashMismatch { offset } => {
                write!(f, "CDN SHA-256 hash mismatch at offset {offset}")
            }
        }
    }
}

/// Applies Telegram's CDN AES-256-CTR keystream in-place starting at `file_offset`.
///
/// `file_offset` must be non-negative, divisible by 16 (AES block size), and below 64 GiB.
pub fn decrypt_cdn_chunk(
    encryption_key: &[u8],
    encryption_iv: &[u8],
    file_offset: i64,
    data: &mut [u8],
) -> Result<(), CdnError> {
    let block = u32::try_from(file_offset / 16)
        .ok()
        .filter(|_| file_offset >= 0 && file_offset % 16 == 0)
        .ok_or(CdnError::UnalignedOffset(file_offset))?;
    let key: [u8; CDN_KEY_LEN] = encryption_key
        .try_into()
        .map_err(|_| CdnError::InvalidKeyLength(encryption_key.len()))?;
    let mut iv: [u8; CDN_IV_LEN] = encryption_iv
        .try_into()
        .map_err(|_| CdnError::InvalidIvLength(encryption_iv.len()))?;

    // It replaces what was there, as opposed to being added to it.
    iv[12..].copy_from_slice(&block.to_be_bytes());

    let mut cipher = Ctr128BE::<Aes256>::new(&key.into(), &iv.into());
    cipher.apply_keystream(data);
    Ok(())
}

/// Verifies that every byte in `plaintext` (starting at `chunk_offset`) is covered by
/// matching SHA-256 digests in `file_hashes`.
pub fn verify_cdn_chunk_hashes(
    chunk_offset: i64,
    plaintext: &[u8],
    file_hashes: &[CdnFileHash],
) -> Result<(), CdnError> {
    if chunk_offset < 0 {
        return Err(CdnError::UnalignedOffset(chunk_offset));
    }
    if plaintext.is_empty() {
        return Ok(());
    }

    let chunk_end = chunk_offset
        .checked_add(plaintext.len() as i64)
        .ok_or(CdnError::UnalignedOffset(chunk_offset))?;
    let mut cursor = chunk_offset;

    while cursor < chunk_end {
        let Some(entry) = file_hashes.iter().find(|h| {
            h.limit > 0 && h.offset == cursor && h.offset.checked_add(i64::from(h.limit)).is_some()
        }) else {
            return Err(CdnError::MissingHash { offset: cursor });
        };

        let rel_start = (entry.offset - chunk_offset) as usize;
        let expected_len = entry.limit as usize;
        let rel_end = rel_start.saturating_add(expected_len);
        if rel_end > plaintext.len() {
            return Err(CdnError::TruncatedChunk {
                offset: entry.offset,
                expected: expected_len,
                actual: plaintext.len().saturating_sub(rel_start),
            });
        }

        let digest: [u8; CDN_HASH_LEN] = Sha256::digest(&plaintext[rel_start..rel_end]).into();
        if !ct_eq_32(&digest, &entry.hash) {
            return Err(CdnError::HashMismatch {
                offset: entry.offset,
            });
        }

        cursor = entry.offset + i64::from(entry.limit);
    }

    Ok(())
}

/// Decrypts a CDN chunk in-place and enforces SHA-256 verification before returning.
///
/// On verification failure, wipes `data` with zeros so unverified bytes are never exposed.
pub fn decrypt_and_verify_cdn_chunk(
    encryption_key: &[u8],
    encryption_iv: &[u8],
    chunk_offset: i64,
    data: &mut [u8],
    file_hashes: &[CdnFileHash],
) -> Result<(), CdnError> {
    decrypt_cdn_chunk(encryption_key, encryption_iv, chunk_offset, data)?;
    if let Err(err) = verify_cdn_chunk_hashes(chunk_offset, data, file_hashes) {
        data.fill(0);
        return Err(err);
    }
    Ok(())
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}
