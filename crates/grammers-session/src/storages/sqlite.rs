// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::collections::HashMap;
use std::fmt;
use std::net::AddrParseError;
use std::path::Path;
use std::sync::Mutex;

#[cfg(feature = "encrypted-storage")]
use grammers_crypto::aead::{AeadError, SecretKey, StretchParams};
use rusqlite::{Connection, OptionalExtension, params};
#[cfg(feature = "encrypted-storage")]
use tracing::warn;

#[cfg(feature = "encrypted-storage")]
use super::sql_common::{
    EncryptionKey, OpenAuthKeyError, decode_params, open_auth_key, open_peer_hash, seal_auth_key,
    seal_peer_hash,
};
use super::sql_common::{
    FORGET_OTHER_SELF, HAS_V2_MIGRATIONS, PeerSubtype, V1_TABLES, V2_MIGRATIONS, V3_TABLE, VERSION,
    decode_peer_info, encode_peer_subtype, restrict_file_permissions,
};
use crate::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use crate::{BoxFuture, DEFAULT_DC, KNOWN_DC_OPTIONS, Session};

struct Database {
    conn: Connection,
    is_memory: bool,
    #[cfg(feature = "encrypted-storage")]
    encryption_key: EncryptionKey,
}

struct Cache {
    pub home_dc: i32,
    pub dc_options: HashMap<i32, DcOption>,
    #[cfg(feature = "encrypted-storage")]
    pub encrypted: bool,
}

/// SQLite-based storage backed by system `libsqlite3` (`rusqlite`). This is the recommended option.
pub struct SqliteSession {
    database: Mutex<Database>,
    cache: Mutex<Cache>,
}

impl fmt::Debug for SqliteSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("SqliteSession");
        #[cfg(feature = "encrypted-storage")]
        if let Ok(cache) = self.cache.lock() {
            s.field("encrypted", &cache.encrypted);
        }
        s.finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum SqliteSessionError {
    Poisoned,
    AddrParse(AddrParseError),
    Sql(rusqlite::Error),
    InvalidAuthKeyLength(usize),
    /// The session was created by a newer version of the library.
    UnsupportedVersion(i64),
    #[cfg(feature = "encrypted-storage")]
    Crypto(AeadError),
}

impl std::error::Error for SqliteSessionError {}

impl fmt::Display for SqliteSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SqliteSessionError::Poisoned => write!(f, "session lock is poisoned"),
            SqliteSessionError::AddrParse(_) => write!(f, "invalid socket address syntax"),
            SqliteSessionError::Sql(err) => write!(f, "{err}"),
            SqliteSessionError::InvalidAuthKeyLength(actual) => {
                write!(f, "invalid auth_key length: expected 256, got {actual}")
            }
            SqliteSessionError::UnsupportedVersion(version) => write!(
                f,
                "session has version {version}, but only up to {VERSION} is supported"
            ),
            #[cfg(feature = "encrypted-storage")]
            SqliteSessionError::Crypto(err) => write!(f, "session encryption error: {err}"),
        }
    }
}

impl From<AddrParseError> for SqliteSessionError {
    fn from(x: AddrParseError) -> Self {
        Self::AddrParse(x)
    }
}

impl From<rusqlite::Error> for SqliteSessionError {
    fn from(x: rusqlite::Error) -> Self {
        Self::Sql(x)
    }
}

#[cfg(feature = "encrypted-storage")]
impl From<AeadError> for SqliteSessionError {
    fn from(x: AeadError) -> Self {
        Self::Crypto(x)
    }
}

#[cfg(feature = "encrypted-storage")]
impl From<OpenAuthKeyError> for SqliteSessionError {
    fn from(x: OpenAuthKeyError) -> Self {
        match x {
            OpenAuthKeyError::Crypto(err) => Self::Crypto(err),
            OpenAuthKeyError::InvalidLength(len) => Self::InvalidAuthKeyLength(len),
        }
    }
}

impl Database {
    fn init(&mut self) -> Result<(), SqliteSessionError> {
        if !self.is_memory {
            self.conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 PRAGMA busy_timeout = 5000;",
            )?;
        }

        let mut user_version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if user_version == VERSION {
            return Ok(());
        }
        if user_version > VERSION {
            return Err(SqliteSessionError::UnsupportedVersion(user_version));
        }

        if user_version == 0 {
            self.migrate_v0_to_v1()?;
            user_version = 1;
        }
        if user_version == 1 {
            self.migrate_v1_to_v2()?;
            user_version = 2;
        }
        if user_version == 2 {
            self.conn.execute(V3_TABLE, [])?;
            user_version = 3;
        }
        if user_version == VERSION {
            // Can't bind PRAGMA parameters, but `VERSION` is a compile-time constant.
            self.conn
                .execute_batch(&format!("PRAGMA user_version = {VERSION};"))?;
        }
        Ok(())
    }

    fn migrate_v0_to_v1(&mut self) -> Result<(), SqliteSessionError> {
        let tx = self.conn.transaction()?;
        for ddl in V1_TABLES {
            tx.execute(ddl, [])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn migrate_v1_to_v2(&mut self) -> Result<(), SqliteSessionError> {
        let tx = self.conn.transaction()?;
        if tx.query_row(HAS_V2_MIGRATIONS, [], |row| row.get::<_, i64>(0))? == 0 {
            for ddl in V2_MIGRATIONS {
                tx.execute(ddl, [])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    #[cfg(feature = "encrypted-storage")]
    fn vacuum_if_file(&self) {
        if !self.is_memory
            && let Err(err) = self
                .conn
                .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
        {
            warn!(%err, "the session file may still have copies of its previous secrets");
        }
    }

    #[cfg(feature = "encrypted-storage")]
    fn load_params(&self) -> Result<Option<StretchParams>, SqliteSessionError> {
        let params = self
            .conn
            .query_row(
                "SELECT salt, memory_kib, iterations, lanes FROM encryption LIMIT 1",
                [],
                |row| Ok((row.get(0)?, [row.get(1)?, row.get(2)?, row.get(3)?])),
            )
            .optional()?;
        Ok(params
            .map(|(salt, numbers)| decode_params(salt, numbers))
            .transpose()?)
    }

    /// Changes the key, and encrypts all with it.
    #[cfg(feature = "encrypted-storage")]
    fn reencrypt_all(&mut self, new_key: EncryptionKey) -> Result<(), SqliteSessionError> {
        let old_key = &self.encryption_key;
        let mut dc_rows = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT dc_id, auth_key FROM dc_option WHERE auth_key IS NOT NULL")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i32>(0)?, row.get::<_, Vec<u8>>(1)?))
            })?;
            for row in rows {
                let (dc_id, blob) = row?;
                let (raw, _) = open_auth_key(old_key, dc_id, &blob)?;
                let resealed = seal_auth_key(&new_key, dc_id, &raw)?;
                dc_rows.push((dc_id, resealed));
            }
        }

        let mut peer_rows = Vec::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT peer_id, hash, sealed_hash FROM peer_info \
                 WHERE hash IS NOT NULL OR sealed_hash IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                ))
            })?;
            for row in rows {
                let (peer_id, plain_hash, sealed_hash) = row?;
                let hash = open_peer_hash(old_key, peer_id, plain_hash, sealed_hash.as_deref())?;
                let (new_plain, new_sealed) = seal_peer_hash(&new_key, peer_id, hash)?;
                peer_rows.push((peer_id, new_plain, new_sealed));
            }
        }

        let had_secrets = !dc_rows.is_empty() || !peer_rows.is_empty();
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM encryption", [])?;
        if let Some(params) = new_key.params() {
            tx.execute(
                "INSERT INTO encryption (salt, memory_kib, iterations, lanes) VALUES (?1, ?2, ?3, ?4)",
                params![params.salt, params.memory_kib, params.iterations, params.lanes],
            )?;
        }
        {
            let mut stmt = tx.prepare("UPDATE dc_option SET auth_key = ?1 WHERE dc_id = ?2")?;
            for (dc_id, blob) in dc_rows {
                stmt.execute(params![blob, dc_id])?;
            }
        }
        {
            let mut stmt =
                tx.prepare("UPDATE peer_info SET hash = ?1, sealed_hash = ?2 WHERE peer_id = ?3")?;
            for (peer_id, plain_hash, sealed_hash) in peer_rows {
                stmt.execute(params![plain_hash, sealed_hash, peer_id])?;
            }
        }
        tx.commit()?;
        self.encryption_key = new_key;
        if had_secrets {
            self.vacuum_if_file();
        }
        Ok(())
    }

    fn load_peer(&self, peer: PeerId) -> Result<Option<PeerInfo>, SqliteSessionError> {
        #[cfg(feature = "encrypted-storage")]
        {
            let raw = if let Some(peer_id) = peer.bot_api_dialog_id() {
                self.conn
                    .query_row(
                        "SELECT peer_id, hash, sealed_hash, subtype FROM peer_info WHERE peer_id = ?1 LIMIT 1",
                        params![peer_id],
                        |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, Option<i64>>(1)?,
                                row.get::<_, Option<Vec<u8>>>(2)?,
                                row.get::<_, Option<i64>>(3)?,
                            ))
                        },
                    )
                    .optional()?
            } else {
                self.conn
                    .query_row(
                        "SELECT peer_id, hash, sealed_hash, subtype FROM peer_info WHERE subtype & ?1 LIMIT 1",
                        params![PeerSubtype::UserSelf as i64],
                        |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, Option<i64>>(1)?,
                                row.get::<_, Option<Vec<u8>>>(2)?,
                                row.get::<_, Option<i64>>(3)?,
                            ))
                        },
                    )
                    .optional()?
            };
            match raw {
                None => Ok(None),
                Some((peer_id, plain_hash, sealed_hash, subtype)) => {
                    let hash = open_peer_hash(
                        &self.encryption_key,
                        peer_id,
                        plain_hash,
                        sealed_hash.as_deref(),
                    )?;
                    Ok(Some(decode_peer_info(peer, peer_id, hash, subtype)))
                }
            }
        }

        #[cfg(not(feature = "encrypted-storage"))]
        {
            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<PeerInfo> {
                let peer_id: i64 = row.get(0)?;
                let hash: Option<i64> = row.get(1)?;
                let subtype: Option<i64> = row.get(2)?;
                Ok(decode_peer_info(peer, peer_id, hash, subtype))
            };

            let result = if let Some(peer_id) = peer.bot_api_dialog_id() {
                self.conn
                    .query_row(
                        "SELECT peer_id, hash, subtype FROM peer_info WHERE peer_id = ?1 LIMIT 1",
                        params![peer_id],
                        map_row,
                    )
                    .optional()?
            } else {
                self.conn
                    .query_row(
                        "SELECT peer_id, hash, subtype FROM peer_info WHERE subtype & ?1 LIMIT 1",
                        params![PeerSubtype::UserSelf as i64],
                        map_row,
                    )
                    .optional()?
            };
            Ok(result)
        }
    }

    /// Stores the peer, but keeps what was known about it if the new information lacks it.
    fn store_peer(&self, peer: PeerInfo) -> Result<(), SqliteSessionError> {
        let peer = if let Some(mut existing_peer) = self.load_peer(peer.id())? {
            existing_peer.extend_info(&peer);
            existing_peer
        } else {
            peer
        };
        let peer_id = peer.id().bot_api_dialog_id_unchecked();
        let hash = peer.auth().map(|a| a.hash());
        let subtype = encode_peer_subtype(&peer);
        if peer.is_self() {
            self.conn
                .prepare_cached(FORGET_OTHER_SELF)?
                .execute(params![PeerSubtype::UserSelf as i64, peer_id])?;
        }
        #[cfg(feature = "encrypted-storage")]
        {
            let (plain_hash, sealed_hash) = seal_peer_hash(&self.encryption_key, peer_id, hash)?;
            self.conn
                .prepare_cached(
                    "INSERT OR REPLACE INTO peer_info (peer_id, hash, sealed_hash, subtype) VALUES (?1, ?2, ?3, ?4)",
                )?
                .execute(params![peer_id, plain_hash, sealed_hash, subtype])?;
        }
        #[cfg(not(feature = "encrypted-storage"))]
        {
            self.conn
                .prepare_cached(
                    "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                )?
                .execute(params![peer_id, hash, subtype])?;
        }
        Ok(())
    }
}

impl SqliteSession {
    /// Open a connection to the SQLite database at `path`,
    /// creating one if it doesn't exist.
    pub async fn open<P: AsRef<Path>>(path: P) -> Result<Self, SqliteSessionError> {
        #[cfg(feature = "encrypted-storage")]
        {
            Self::open_encrypted(path, SecretKey::empty()).await
        }
        #[cfg(not(feature = "encrypted-storage"))]
        {
            Self::open_internal(path.as_ref())
        }
    }

    /// Open a connection to the SQLite database at `path` using `ChaCha20-Poly1305`
    /// AEAD encryption for stored auth keys and peer access hashes.
    ///
    /// The key can be a passphrase, as Argon2id makes it expensive to guess. This takes about a
    /// tenth of a second and 64 MiB of memory, but several seconds in builds without optimizations.
    ///
    /// If `key` is non-empty and the database has unencrypted rows, or was encrypted by an older
    /// version without Argon2id, they are converted in-place on open.
    #[cfg(feature = "encrypted-storage")]
    pub async fn open_encrypted<P: AsRef<Path>>(
        path: P,
        key: impl Into<SecretKey>,
    ) -> Result<Self, SqliteSessionError> {
        Self::open_internal(path.as_ref(), key.into())
    }

    /// Rotates the encryption key for all stored auth keys and peer hashes in-place,
    /// vacuuming freed SQLite pages when backed by a file.
    #[cfg(feature = "encrypted-storage")]
    pub async fn rotate_encryption_key(
        &self,
        new_key: impl Into<SecretKey>,
    ) -> Result<(), SqliteSessionError> {
        let new_key = EncryptionKey::generate(new_key.into())?;
        let encrypted = !new_key.is_empty();
        let mut db = self
            .database
            .lock()
            .map_err(|_| SqliteSessionError::Poisoned)?;
        db.reencrypt_all(new_key)?;
        self.cache
            .lock()
            .map_err(|_| SqliteSessionError::Poisoned)?
            .encrypted = encrypted;
        Ok(())
    }

    /// Returns `true` when this session encrypts persisted secrets with a non-empty key.
    #[cfg(feature = "encrypted-storage")]
    pub fn is_encrypted(&self) -> Result<bool, SqliteSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| SqliteSessionError::Poisoned)?
            .encrypted)
    }

    fn open_internal(
        path: &Path,
        #[cfg(feature = "encrypted-storage")] encryption_key: SecretKey,
    ) -> Result<Self, SqliteSessionError> {
        let is_memory = path == Path::new(":memory:");
        let conn = if is_memory {
            Connection::open_in_memory()?
        } else {
            Connection::open(path)?
        };
        restrict_file_permissions(path);

        let mut db = Database {
            conn,
            is_memory,
            #[cfg(feature = "encrypted-storage")]
            encryption_key: EncryptionKey::new(SecretKey::empty(), None)?,
        };
        db.init()?;
        #[cfg(feature = "encrypted-storage")]
        if !encryption_key.is_empty() {
            db.encryption_key = EncryptionKey::new(encryption_key, db.load_params()?)?;
        }

        let home_dc = db
            .conn
            .query_row("SELECT dc_id FROM dc_home LIMIT 1", [], |row| {
                row.get::<_, i32>(0)
            })
            .optional()?
            .unwrap_or(DEFAULT_DC);

        #[cfg(feature = "encrypted-storage")]
        let mut needs_encryption_migration = db.encryption_key.is_outdated()?;

        let mut dc_options = HashMap::new();
        {
            let mut stmt = db
                .conn
                .prepare("SELECT dc_id, ipv4, ipv6, auth_key FROM dc_option")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, i32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, ipv4, ipv6, auth_key) = row?;
                #[cfg(feature = "encrypted-storage")]
                let auth_key = match auth_key {
                    None => None,
                    Some(bytes) => {
                        let (bytes, was_legacy_plain) =
                            open_auth_key(&db.encryption_key, id, &bytes)?;
                        if was_legacy_plain && !db.encryption_key.is_empty() {
                            needs_encryption_migration = true;
                        }
                        Some(bytes)
                    }
                };
                #[cfg(not(feature = "encrypted-storage"))]
                let auth_key =
                    match auth_key {
                        None => None,
                        Some(bytes) => Some(bytes.try_into().map_err(|v: Vec<u8>| {
                            SqliteSessionError::InvalidAuthKeyLength(v.len())
                        })?),
                    };
                dc_options.insert(
                    id,
                    DcOption {
                        id,
                        ipv4: ipv4.parse()?,
                        ipv6: ipv6.parse()?,
                        auth_key,
                    },
                );
            }
        }

        #[cfg(feature = "encrypted-storage")]
        if !db.encryption_key.is_empty() {
            let has_plain_peer_hash: bool = db.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM peer_info WHERE hash IS NOT NULL)",
                [],
                |row| row.get(0),
            )?;
            if has_plain_peer_hash {
                needs_encryption_migration = true;
            }
            if needs_encryption_migration {
                let passphrase = db.encryption_key.passphrase().clone();
                db.reencrypt_all(EncryptionKey::generate(passphrase)?)?;
            }
        }

        #[cfg(feature = "encrypted-storage")]
        let encrypted = !db.encryption_key.is_empty();
        Ok(SqliteSession {
            database: Mutex::new(db),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
                #[cfg(feature = "encrypted-storage")]
                encrypted,
            }),
        })
    }
}

impl Session for SqliteSession {
    type Error = SqliteSessionError;

    fn home_dc_id(&self) -> Result<i32, SqliteSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| SqliteSessionError::Poisoned)?
            .home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        let ok = match self.cache.lock() {
            Err(_) => Err(SqliteSessionError::Poisoned),
            Ok(mut x) => {
                x.home_dc = dc_id;
                Ok(())
            }
        };
        Box::pin(async move {
            ok?;
            let mut db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            let tx = db.conn.transaction()?;
            tx.execute("DELETE FROM dc_home", [])?;
            tx.execute("INSERT INTO dc_home (dc_id) VALUES (?1)", params![dc_id])?;
            tx.commit()?;
            Ok(())
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, SqliteSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| SqliteSessionError::Poisoned)?
            .dc_options
            .get(&dc_id)
            .cloned()
            .or_else(|| {
                KNOWN_DC_OPTIONS
                    .iter()
                    .find(|dc_option| dc_option.id == dc_id)
                    .cloned()
            }))
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        let ok = match self.cache.lock() {
            Err(_) => Err(SqliteSessionError::Poisoned),
            Ok(mut x) => {
                x.dc_options.insert(dc_option.id, dc_option.clone());
                Ok(())
            }
        };

        let dc_option = dc_option.clone();
        Box::pin(async move {
            ok?;
            let db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            #[cfg(feature = "encrypted-storage")]
            let auth_blob = match dc_option.auth_key {
                Some(k) => Some(seal_auth_key(&db.encryption_key, dc_option.id, &k)?),
                None => None,
            };
            #[cfg(not(feature = "encrypted-storage"))]
            let auth_blob = dc_option.auth_key.map(|k| k.to_vec());
            db.conn.execute(
                "INSERT OR REPLACE INTO dc_option (dc_id, ipv4, ipv6, auth_key) VALUES (?1, ?2, ?3, ?4)",
                params![
                    dc_option.id,
                    dc_option.ipv4.to_string(),
                    dc_option.ipv6.to_string(),
                    auth_blob,
                ],
            )?;
            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, SqliteSessionError>> {
        Box::pin(async move {
            let db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            db.load_peer(peer)
        })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        self.cache_peers(vec![peer])
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        Box::pin(async move {
            let db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            // Can be unchecked because nothing else uses the connection while it's locked.
            let tx = db.conn.unchecked_transaction()?;
            for peer in peers {
                db.store_peer(peer)?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, SqliteSessionError>> {
        Box::pin(async move {
            let db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            let mut state = db
                .conn
                .query_row(
                    "SELECT pts, qts, date, seq FROM update_state LIMIT 1",
                    [],
                    |row| {
                        Ok(UpdatesState {
                            pts: row.get(0)?,
                            qts: row.get(1)?,
                            date: row.get(2)?,
                            seq: row.get(3)?,
                            channels: Vec::new(),
                        })
                    },
                )
                .optional()?
                .unwrap_or_default();

            let mut stmt = db.conn.prepare("SELECT peer_id, pts FROM channel_state")?;
            let rows = stmt.query_map([], |row| {
                Ok(ChannelState {
                    id: row.get(0)?,
                    pts: row.get(1)?,
                })
            })?;
            for row in rows {
                state.channels.push(row?);
            }
            Ok(state)
        })
    }

    fn set_update_state(
        &self,
        update: UpdateState,
    ) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        Box::pin(async move {
            let mut db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            let tx = db.conn.transaction()?;

            match update {
                UpdateState::All(updates_state) => {
                    tx.execute("DELETE FROM update_state", [])?;
                    tx.execute(
                        "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, ?2, ?3, ?4)",
                        params![
                            updates_state.pts,
                            updates_state.qts,
                            updates_state.date,
                            updates_state.seq,
                        ],
                    )?;

                    tx.execute("DELETE FROM channel_state", [])?;
                    for channel in updates_state.channels {
                        tx.execute(
                            "INSERT INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                            params![channel.id, channel.pts],
                        )?;
                    }
                }
                UpdateState::Primary { pts, date, seq } => {
                    let updated = tx.execute(
                        "UPDATE update_state SET pts = ?1, date = ?2, seq = ?3",
                        params![pts, date, seq],
                    )?;
                    if updated == 0 {
                        tx.execute(
                            "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, 0, ?2, ?3)",
                            params![pts, date, seq],
                        )?;
                    }
                }
                UpdateState::Secondary { qts } => {
                    let updated = tx.execute("UPDATE update_state SET qts = ?1", params![qts])?;
                    if updated == 0 {
                        tx.execute(
                            "INSERT INTO update_state (pts, qts, date, seq) VALUES (0, ?1, 0, 0)",
                            params![qts],
                        )?;
                    }
                }
                UpdateState::Channel { id, pts } => {
                    tx.execute(
                        "INSERT OR REPLACE INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                        params![id, pts],
                    )?;
                }
            }

            tx.commit()?;
            Ok(())
        })
    }
}
