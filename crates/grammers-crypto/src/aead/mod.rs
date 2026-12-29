// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Authenticated encryption (`ChaCha20-Poly1305`) for local session and client storage.
//!
//! Derives a 256-bit key per associated-data context via domain-separated `SHA-256`. That's only
//! enough for random secrets, so passphrases have to go through [`SecretKey::stretch`] first.
//!
//! Generates a fresh 96-bit random nonce per seal via `getrandom`, and wraps sensitive
//! key material and decrypted plaintexts in [`zeroize::Zeroizing`].
//!
//! When the configured key is empty (headless / no-keychain mode), blobs are explicitly
//! tagged with the format's plaintext magic header so encrypted and unencrypted blobs can
//! never be confused and key rotation can seamlessly upgrade them.

use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};
pub use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

/// Nonce length in bytes for `ChaCha20-Poly1305`.
const NONCE_LEN: usize = 12;

/// Zeroizing secret passphrase wrapper that redacts its contents in [`fmt::Debug`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretKey(Zeroizing<String>);

impl SecretKey {
    /// Wraps a secret passphrase in zeroizing memory.
    pub fn new(secret: impl Into<String>) -> Self {
        Self(Zeroizing::new(secret.into()))
    }

    /// Returns an empty key (explicit plaintext mode).
    pub fn empty() -> Self {
        Self(Zeroizing::new(String::new()))
    }

    /// Returns `true` when no passphrase is configured.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Borrows the underlying secret string.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Derives a random-looking key with Argon2id, so that guessing the passphrase is expensive.
    ///
    /// The result is always the same for the same parameters, and empty if there's no passphrase.
    /// It takes about a tenth of a second and 64 MiB of memory, but several seconds in builds
    /// without optimizations.
    pub fn stretch(&self, params: &StretchParams) -> Result<Self, AeadError> {
        if self.is_empty() {
            return Ok(Self::empty());
        }
        if params.memory_kib > StretchParams::MAX_MEMORY_KIB
            || params.iterations > StretchParams::MAX_ITERATIONS
        {
            return Err(AeadError::InvalidParams);
        }
        let mut key = Zeroizing::new([0; 32]);
        let argon2_params = Params::new(
            params.memory_kib,
            params.iterations,
            params.lanes,
            Some(key.len()),
        )
        .map_err(|_| AeadError::InvalidParams)?;
        Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params)
            .hash_password_into(self.as_str().as_bytes(), &params.salt, &mut *key)
            .map_err(|_| AeadError::InvalidParams)?;
        Ok(Self::new(crate::hex::to_hex(&*key)))
    }
}

/// The parameters of [`SecretKey::stretch`]. They're not secret, and are needed to do it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StretchParams {
    /// Makes the result different for each use of the same passphrase.
    pub salt: [u8; 16],
    /// How much memory is used, in KiB.
    pub memory_kib: u32,
    /// How many times that memory is written.
    pub iterations: u32,
    /// How many parts of the memory can be written at once. Here, it's still done one by one.
    pub lanes: u32,
}

impl StretchParams {
    /// More than this is not accepted, or a modified file could use up all the memory or time.
    const MAX_MEMORY_KIB: u32 = 1024 * 1024;
    const MAX_ITERATIONS: u32 = 100;

    /// Generates a salt for the second option that [RFC 9106] recommends, but with a single lane.
    ///
    /// More would only help those who guess, as they can compute them all at once.
    ///
    /// [RFC 9106]: https://www.rfc-editor.org/rfc/rfc9106.html#section-4
    pub fn generate() -> Result<Self, AeadError> {
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).map_err(|e| AeadError::Rng(e.to_string()))?;
        Ok(Self {
            salt,
            memory_kib: 64 * 1024,
            iterations: 3,
            lanes: 1,
        })
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            f.write_str("SecretKey(<empty>)")
        } else {
            f.write_str("SecretKey(<redacted>)")
        }
    }
}

impl From<String> for SecretKey {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretKey {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Errors returned while sealing or opening AEAD envelopes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AeadError {
    /// Operating system RNG failed while generating a nonce or a salt.
    Rng(String),
    /// The parameters to derive a key from a passphrase are not valid, or too expensive.
    InvalidParams,
    /// Envelope header is truncated or has an unknown magic tag.
    InvalidFormat,
    /// An encrypted envelope was opened without providing an encryption key.
    MissingKey,
    /// AEAD encryption or authentication/decryption failed (wrong key, wrong AAD, or tampered data).
    AeadFailed,
}

impl std::error::Error for AeadError {}

impl fmt::Display for AeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AeadError::Rng(err) => write!(f, "random data generation failed: {err}"),
            AeadError::InvalidParams => write!(f, "invalid key derivation parameters"),
            AeadError::InvalidFormat => write!(f, "invalid encrypted blob format"),
            AeadError::MissingKey => {
                write!(
                    f,
                    "session blob is encrypted but no encryption key was provided"
                )
            }
            AeadError::AeadFailed => write!(f, "authentication or decryption failed"),
        }
    }
}

/// Wire format parameters for versioned, domain-separated AEAD envelopes.
///
/// Callers with their own on-disk header magic or KDF domain (for example,
/// backward-compatible application databases) can instantiate a custom
/// [`EnvelopeFormat`], while `grammers-session` uses [`EnvelopeFormat::GRAMMERS_V2`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeFormat {
    /// 8-byte magic header prepended to `ChaCha20-Poly1305` sealed blobs.
    pub encrypted_magic: &'static [u8; 8],
    /// 8-byte magic header prepended to explicitly unencrypted blobs (empty key).
    pub plaintext_magic: &'static [u8; 8],
    /// Domain separation prefix mixed into the SHA-256 key derivation.
    pub kdf_domain: &'static [u8],
}

impl EnvelopeFormat {
    /// Envelope format used by `grammers-session` encrypted storages, whose secrets are the result
    /// of [`SecretKey::stretch`].
    pub const GRAMMERS_V2: Self = Self {
        encrypted_magic: b"GRMSKEY2",
        plaintext_magic: b"GRMSRAW2",
        kdf_domain: b"grammers-session:aead:v2:",
    };

    /// Envelope format of older encrypted storages, whose secrets are the passphrases themselves.
    /// It's also the one of the functions of this module, which should only be given random secrets.
    pub const GRAMMERS_V1: Self = Self {
        encrypted_magic: b"GRMSKEY1",
        plaintext_magic: b"GRMSRAW1",
        kdf_domain: b"grammers-session:aead:v1:",
    };

    /// Derives a 32-byte symmetric key from `passphrase` and `context`.
    fn derive_key(&self, passphrase: &str, context: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut hasher = Sha256::new();
        hasher.update(self.kdf_domain);
        hasher.update((context.len() as u64).to_le_bytes());
        hasher.update(context);
        hasher.update(passphrase.as_bytes());
        let digest = hasher.finalize();
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&digest);
        key
    }

    /// Seals `plaintext` with `key_secret`, binding `aad` as associated authenticated data.
    ///
    /// If `key_secret` is empty, stores a tagged plaintext blob (`plaintext_magic`).
    pub fn seal(
        &self,
        key_secret: &str,
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, AeadError> {
        if key_secret.is_empty() {
            let mut out = Vec::with_capacity(self.plaintext_magic.len() + plaintext.len());
            out.extend_from_slice(self.plaintext_magic);
            out.extend_from_slice(plaintext);
            return Ok(out);
        }

        let key_bytes = self.derive_key(key_secret, aad);
        let cipher = ChaCha20Poly1305::new(&Key::from(*key_bytes));

        let mut nonce_bytes = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce_bytes).map_err(|e| AeadError::Rng(e.to_string()))?;
        let nonce = Nonce::from(nonce_bytes);

        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| AeadError::AeadFailed)?;

        let mut out = Vec::with_capacity(self.encrypted_magic.len() + NONCE_LEN + ciphertext.len());
        out.extend_from_slice(self.encrypted_magic);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Opens an envelope produced by [`Self::seal`], verifying `aad` and returning
    /// zeroizing plaintext bytes.
    pub fn open(
        &self,
        key_secret: &str,
        aad: &[u8],
        blob: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, AeadError> {
        if blob.len() < self.encrypted_magic.len() {
            return Err(AeadError::InvalidFormat);
        }
        let (magic, rest) = blob.split_at(self.encrypted_magic.len());
        if magic == self.plaintext_magic {
            return Ok(Zeroizing::new(rest.to_vec()));
        }
        if magic != self.encrypted_magic {
            return Err(AeadError::InvalidFormat);
        }
        if key_secret.is_empty() {
            return Err(AeadError::MissingKey);
        }
        if rest.len() < NONCE_LEN {
            return Err(AeadError::InvalidFormat);
        }
        let (nonce_bytes, ciphertext) = rest.split_at(NONCE_LEN);
        let nonce_arr: [u8; NONCE_LEN] = nonce_bytes
            .try_into()
            .map_err(|_| AeadError::InvalidFormat)?;
        let key_bytes = self.derive_key(key_secret, aad);
        let cipher = ChaCha20Poly1305::new(&Key::from(*key_bytes));
        let nonce = Nonce::from(nonce_arr);
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|_| AeadError::AeadFailed)?;
        Ok(Zeroizing::new(plaintext))
    }

    /// Re-seals `blob` from `old_key` to `new_key` under the same `aad`.
    pub fn rotate(
        &self,
        old_key: &str,
        new_key: &str,
        aad: &[u8],
        blob: &[u8],
    ) -> Result<Vec<u8>, AeadError> {
        let plaintext = self.open(old_key, aad, blob)?;
        self.seal(new_key, aad, &plaintext)
    }

    /// Returns `true` when `blob` starts with [`Self::encrypted_magic`].
    pub fn is_encrypted(&self, blob: &[u8]) -> bool {
        blob.starts_with(self.encrypted_magic)
    }

    /// Returns `true` when `blob` starts with [`Self::plaintext_magic`].
    pub fn is_plaintext(&self, blob: &[u8]) -> bool {
        blob.starts_with(self.plaintext_magic)
    }
}

/// Seals `plaintext` using [`EnvelopeFormat::GRAMMERS_V1`].
pub fn seal(key_secret: &str, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, AeadError> {
    EnvelopeFormat::GRAMMERS_V1.seal(key_secret, aad, plaintext)
}

/// Opens a blob sealed with [`EnvelopeFormat::GRAMMERS_V1`].
pub fn open(key_secret: &str, aad: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, AeadError> {
    EnvelopeFormat::GRAMMERS_V1.open(key_secret, aad, blob)
}

/// Re-seals a [`EnvelopeFormat::GRAMMERS_V1`] blob from `old_key` to `new_key`.
pub fn rotate(old_key: &str, new_key: &str, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>, AeadError> {
    EnvelopeFormat::GRAMMERS_V1.rotate(old_key, new_key, aad, blob)
}

/// Returns `true` when `blob` carries the [`EnvelopeFormat::GRAMMERS_V1`] encrypted header.
pub fn is_encrypted(blob: &[u8]) -> bool {
    EnvelopeFormat::GRAMMERS_V1.is_encrypted(blob)
}
