// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Shared SQL schema and peer encoding helpers for SQLite and Turso session storages.

use std::path::Path;

#[cfg(feature = "encrypted-storage")]
use grammers_crypto::aead::{AeadError, EnvelopeFormat, SecretKey, StretchParams, Zeroizing};

use crate::types::{ChannelKind, PeerAuth, PeerId, PeerInfo, PeerKind};

pub(crate) const VERSION: i64 = 3;

pub(crate) const V1_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS dc_home (
        dc_id INTEGER NOT NULL,
        PRIMARY KEY(dc_id))",
    "CREATE TABLE IF NOT EXISTS dc_option (
        dc_id INTEGER NOT NULL,
        ipv4 TEXT NOT NULL,
        ipv6 TEXT NOT NULL,
        auth_key BLOB,
        PRIMARY KEY (dc_id))",
    "CREATE TABLE IF NOT EXISTS peer_info (
        peer_id INTEGER NOT NULL,
        hash INTEGER,
        subtype INTEGER,
        PRIMARY KEY (peer_id))",
    "CREATE TABLE IF NOT EXISTS update_state (
        pts INTEGER NOT NULL,
        qts INTEGER NOT NULL,
        date INTEGER NOT NULL,
        seq INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS channel_state (
        peer_id INTEGER NOT NULL,
        pts INTEGER NOT NULL,
        PRIMARY KEY (peer_id))",
];

pub(crate) const V2_MIGRATIONS: &[&str] = &["ALTER TABLE peer_info ADD COLUMN sealed_hash BLOB"];

/// How the key of an encrypted session is derived from its passphrase, in a single row.
pub(crate) const V3_TABLE: &str = "CREATE TABLE IF NOT EXISTS encryption (
        salt BLOB NOT NULL,
        memory_kib INTEGER NOT NULL,
        iterations INTEGER NOT NULL,
        lanes INTEGER NOT NULL)";

/// Given [`PeerSubtype::UserSelf`] and the ID of the logged-in user, makes sure there's no other.
/// There may be if the session was previously used with a different account.
pub(crate) const FORGET_OTHER_SELF: &str =
    "UPDATE peer_info SET subtype = subtype & ~?1 WHERE subtype & ?1 AND peer_id != ?2";

/// Whether [`V2_MIGRATIONS`] are already applied. The version is updated after them, so if that was
/// interrupted, they are, but the version says otherwise.
pub(crate) const HAS_V2_MIGRATIONS: &str =
    "SELECT COUNT(*) FROM pragma_table_info('peer_info') WHERE name = 'sealed_hash'";

#[repr(u8)]
pub(crate) enum PeerSubtype {
    UserSelf = 1,
    UserBot = 2,
    UserSelfBot = 3,
    Megagroup = 4,
    Broadcast = 8,
    Gigagroup = 12,
    Community = 16,
}

pub(crate) fn encode_peer_subtype(peer: &PeerInfo) -> Option<i64> {
    let subtype = match peer {
        PeerInfo::User { bot, is_self, .. } => {
            match (bot.unwrap_or_default(), is_self.unwrap_or_default()) {
                (true, true) => Some(PeerSubtype::UserSelfBot),
                (true, false) => Some(PeerSubtype::UserBot),
                (false, true) => Some(PeerSubtype::UserSelf),
                (false, false) => None,
            }
        }
        PeerInfo::Chat { .. } => None,
        PeerInfo::Channel { kind, .. } => kind.map(|kind| match kind {
            ChannelKind::Megagroup => PeerSubtype::Megagroup,
            ChannelKind::Broadcast => PeerSubtype::Broadcast,
            ChannelKind::Gigagroup => PeerSubtype::Gigagroup,
            ChannelKind::Community => PeerSubtype::Community,
        }),
    };
    subtype.map(|s| s as i64)
}

pub(crate) fn decode_peer_info(
    peer: PeerId,
    peer_id: i64,
    hash: Option<i64>,
    subtype: Option<i64>,
) -> PeerInfo {
    let subtype = subtype.map(|s| s as u8);
    match peer.kind() {
        PeerKind::User => PeerInfo::User {
            id: PeerId::user_unchecked(peer_id).bare_id_unchecked(),
            auth: hash.map(PeerAuth::from_hash),
            bot: subtype.map(|s| s & PeerSubtype::UserBot as u8 != 0),
            is_self: subtype.map(|s| s & PeerSubtype::UserSelf as u8 != 0),
        },
        PeerKind::Chat => PeerInfo::Chat {
            id: peer.bare_id_unchecked(),
        },
        PeerKind::Channel => PeerInfo::Channel {
            id: peer.bare_id_unchecked(),
            auth: hash.map(PeerAuth::from_hash),
            kind: subtype.and_then(|s| {
                if (s & PeerSubtype::Gigagroup as u8) == PeerSubtype::Gigagroup as u8 {
                    Some(ChannelKind::Gigagroup)
                } else if s & PeerSubtype::Broadcast as u8 != 0 {
                    Some(ChannelKind::Broadcast)
                } else if s & PeerSubtype::Megagroup as u8 != 0 {
                    Some(ChannelKind::Megagroup)
                } else if s & PeerSubtype::Community as u8 != 0 {
                    Some(ChannelKind::Community)
                } else {
                    None
                }
            }),
        },
    }
}

pub(crate) fn restrict_file_permissions(path: &Path) {
    if path == Path::new(":memory:") {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
}

#[cfg(feature = "encrypted-storage")]
pub(crate) fn dc_auth_key_aad(dc_id: i32) -> Vec<u8> {
    let mut aad = Vec::with_capacity(23);
    aad.extend_from_slice(b"dc_option:auth_key:");
    aad.extend_from_slice(&dc_id.to_le_bytes());
    aad
}

#[cfg(feature = "encrypted-storage")]
pub(crate) fn peer_hash_aad(peer_id: i64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(23);
    aad.extend_from_slice(b"peer_info:hash:");
    aad.extend_from_slice(&peer_id.to_le_bytes());
    aad
}

/// What the secrets of a session are encrypted with. It's empty if they aren't.
#[cfg(feature = "encrypted-storage")]
pub(crate) struct EncryptionKey {
    /// Only used for secrets that were encrypted by older versions, which didn't stretch it.
    passphrase: SecretKey,
    stretched: SecretKey,
    params: Option<StretchParams>,
}

#[cfg(feature = "encrypted-storage")]
impl EncryptionKey {
    /// The key for a session that has the given parameters, if any.
    pub(crate) fn new(
        passphrase: SecretKey,
        params: Option<StretchParams>,
    ) -> Result<Self, AeadError> {
        let stretched = match &params {
            Some(params) => passphrase.stretch(params)?,
            None => SecretKey::empty(),
        };
        Ok(Self {
            passphrase,
            stretched,
            params,
        })
    }

    /// Another key from the same passphrase or a new one. Its parameters have to be saved.
    pub(crate) fn generate(passphrase: SecretKey) -> Result<Self, AeadError> {
        let params = if passphrase.is_empty() {
            None
        } else {
            Some(new_params()?)
        };
        Self::new(passphrase, params)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.passphrase.is_empty()
    }

    pub(crate) fn passphrase(&self) -> &SecretKey {
        &self.passphrase
    }

    pub(crate) fn params(&self) -> Option<&StretchParams> {
        self.params.as_ref()
    }

    /// Whether [`Self::generate`] would now make a better key.
    pub(crate) fn is_outdated(&self) -> Result<bool, AeadError> {
        let Some(params) = &self.params else {
            return Ok(!self.is_empty());
        };
        let salt = params.salt;
        Ok(!self.is_empty()
            && *params
                != StretchParams {
                    salt,
                    ..new_params()?
                })
    }

    fn seal(&self, aad: &[u8], secret: &[u8]) -> Result<Vec<u8>, AeadError> {
        if self.stretched.is_empty() {
            // Otherwise, it would be stored as is.
            return Err(AeadError::MissingKey);
        }
        EnvelopeFormat::GRAMMERS_V2.seal(self.stretched.as_str(), aad, secret)
    }

    fn open(&self, aad: &[u8], blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, AeadError> {
        if EnvelopeFormat::GRAMMERS_V2.is_encrypted(blob) {
            EnvelopeFormat::GRAMMERS_V2.open(self.stretched.as_str(), aad, blob)
        } else {
            EnvelopeFormat::GRAMMERS_V1.open(self.passphrase.as_str(), aad, blob)
        }
    }
}

#[cfg(feature = "encrypted-storage")]
fn new_params() -> Result<StretchParams, AeadError> {
    let mut params = StretchParams::generate()?;
    if cfg!(test) {
        // There can be many tests at once, and they don't need to be safe.
        params.memory_kib = 64;
    }
    Ok(params)
}

/// The parameters in a row of [`V3_TABLE`].
#[cfg(feature = "encrypted-storage")]
pub(crate) fn decode_params(
    salt: Vec<u8>,
    [memory_kib, iterations, lanes]: [i64; 3],
) -> Result<StretchParams, AeadError> {
    let number = |number: i64| number.try_into().map_err(|_| AeadError::InvalidParams);
    Ok(StretchParams {
        salt: salt.try_into().map_err(|_| AeadError::InvalidParams)?,
        memory_kib: number(memory_kib)?,
        iterations: number(iterations)?,
        lanes: number(lanes)?,
    })
}

#[cfg(feature = "encrypted-storage")]
pub(crate) fn seal_auth_key(
    key: &EncryptionKey,
    dc_id: i32,
    raw: &[u8; 256],
) -> Result<Vec<u8>, AeadError> {
    if key.is_empty() {
        return Ok(raw.to_vec());
    }
    key.seal(&dc_auth_key_aad(dc_id), raw)
}

#[cfg(feature = "encrypted-storage")]
pub(crate) enum OpenAuthKeyError {
    Crypto(AeadError),
    InvalidLength(usize),
}

/// The authorization key, and whether it wasn't encrypted.
#[cfg(feature = "encrypted-storage")]
pub(crate) fn open_auth_key(
    key: &EncryptionKey,
    dc_id: i32,
    blob: &[u8],
) -> Result<([u8; 256], bool), OpenAuthKeyError> {
    // One without encryption could start with the same bytes, but their lengths are different.
    if let Ok(raw) = <[u8; 256]>::try_from(blob) {
        return Ok((raw, true));
    }
    let formats = [EnvelopeFormat::GRAMMERS_V1, EnvelopeFormat::GRAMMERS_V2];
    let is_plaintext = formats.iter().any(|format| format.is_plaintext(blob));
    if !is_plaintext && !formats.iter().any(|format| format.is_encrypted(blob)) {
        return Err(OpenAuthKeyError::InvalidLength(blob.len()));
    }
    let opened = key
        .open(&dc_auth_key_aad(dc_id), blob)
        .map_err(OpenAuthKeyError::Crypto)?;
    let bytes = <[u8; 256]>::try_from(opened.as_slice())
        .map_err(|_| OpenAuthKeyError::InvalidLength(opened.len()))?;
    Ok((bytes, is_plaintext))
}

#[cfg(feature = "encrypted-storage")]
pub(crate) fn seal_peer_hash(
    key: &EncryptionKey,
    peer_id: i64,
    hash: Option<i64>,
) -> Result<(Option<i64>, Option<Vec<u8>>), AeadError> {
    let Some(hash) = hash else {
        return Ok((None, None));
    };
    if key.is_empty() {
        return Ok((Some(hash), None));
    }
    let sealed = key.seal(&peer_hash_aad(peer_id), &hash.to_le_bytes())?;
    Ok((None, Some(sealed)))
}

#[cfg(feature = "encrypted-storage")]
pub(crate) fn open_peer_hash(
    key: &EncryptionKey,
    peer_id: i64,
    plain_hash: Option<i64>,
    sealed_hash: Option<&[u8]>,
) -> Result<Option<i64>, AeadError> {
    if let Some(blob) = sealed_hash {
        let opened = key.open(&peer_hash_aad(peer_id), blob)?;
        let bytes: [u8; 8] = opened
            .as_slice()
            .try_into()
            .map_err(|_| AeadError::InvalidFormat)?;
        Ok(Some(i64::from_le_bytes(bytes)))
    } else {
        Ok(plain_hash)
    }
}
