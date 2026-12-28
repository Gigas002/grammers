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
use grammers_crypto::aead::{AeadError, SecretKey};
use tokio::sync::Mutex as AsyncMutex;
use turso::{Builder, Connection, Database, Row, Value, params};

#[cfg(feature = "encrypted-storage")]
use super::sql_common::{
    OpenedAuthKey, open_auth_key, open_peer_hash, seal_auth_key, seal_peer_hash,
};
use super::sql_common::{
    PeerSubtype, V1_TABLES, V2_MIGRATIONS, VERSION, decode_peer_info, encode_peer_subtype,
    restrict_file_permissions,
};
use crate::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use crate::{BoxFuture, DEFAULT_DC, KNOWN_DC_OPTIONS, Session};

struct TursoDb {
    _db: Database,
    conn: Connection,
    #[cfg(feature = "encrypted-storage")]
    is_memory: bool,
    #[cfg(feature = "encrypted-storage")]
    encryption_key: SecretKey,
}

struct Cache {
    pub home_dc: i32,
    pub dc_options: HashMap<i32, DcOption>,
    #[cfg(feature = "encrypted-storage")]
    pub encrypted: bool,
}

/// Experimental pure-Rust SQLite-compatible storage backed by `turso`.
pub struct TursoSession {
    database: AsyncMutex<TursoDb>,
    cache: Mutex<Cache>,
}

impl fmt::Debug for TursoSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("TursoSession");
        #[cfg(feature = "encrypted-storage")]
        if let Ok(cache) = self.cache.lock() {
            s.field("encrypted", &cache.encrypted);
        }
        s.finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum TursoSessionError {
    Poisoned,
    AddrParse(AddrParseError),
    Sql(turso::Error),
    InvalidPath,
    InvalidAuthKeyLength(usize),
    UnexpectedColumnType(&'static str),
    #[cfg(feature = "encrypted-storage")]
    Crypto(AeadError),
}

impl std::error::Error for TursoSessionError {}

impl fmt::Display for TursoSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TursoSessionError::Poisoned => write!(f, "session lock is poisoned"),
            TursoSessionError::AddrParse(_) => write!(f, "invalid socket address syntax"),
            TursoSessionError::Sql(err) => write!(f, "{err}"),
            TursoSessionError::InvalidPath => write!(f, "non-UTF-8 database path"),
            TursoSessionError::InvalidAuthKeyLength(actual) => {
                write!(f, "invalid auth_key length: expected 256, got {actual}")
            }
            TursoSessionError::UnexpectedColumnType(expected) => {
                write!(f, "unexpected column type: expected {expected}")
            }
            #[cfg(feature = "encrypted-storage")]
            TursoSessionError::Crypto(err) => write!(f, "session encryption error: {err}"),
        }
    }
}

impl From<AddrParseError> for TursoSessionError {
    fn from(x: AddrParseError) -> Self {
        Self::AddrParse(x)
    }
}

impl From<turso::Error> for TursoSessionError {
    fn from(x: turso::Error) -> Self {
        Self::Sql(x)
    }
}

#[cfg(feature = "encrypted-storage")]
impl From<AeadError> for TursoSessionError {
    fn from(x: AeadError) -> Self {
        Self::Crypto(x)
    }
}

fn col_i64(row: &Row, idx: usize) -> Result<i64, TursoSessionError> {
    match row.get_value(idx)? {
        Value::Integer(v) => Ok(v),
        _ => Err(TursoSessionError::UnexpectedColumnType("INTEGER")),
    }
}

fn col_opt_i64(row: &Row, idx: usize) -> Result<Option<i64>, TursoSessionError> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Integer(v) => Ok(Some(v)),
        _ => Err(TursoSessionError::UnexpectedColumnType("INTEGER|NULL")),
    }
}

fn col_text(row: &Row, idx: usize) -> Result<String, TursoSessionError> {
    match row.get_value(idx)? {
        Value::Text(s) => Ok(s),
        _ => Err(TursoSessionError::UnexpectedColumnType("TEXT")),
    }
}

fn col_opt_blob(row: &Row, idx: usize) -> Result<Option<Vec<u8>>, TursoSessionError> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Blob(b) => Ok(Some(b)),
        _ => Err(TursoSessionError::UnexpectedColumnType("BLOB|NULL")),
    }
}

impl TursoDb {
    async fn init(&self) -> Result<(), TursoSessionError> {
        let mut user_version = 0_i64;
        {
            let mut rows = self.conn.query("PRAGMA user_version", ()).await?;
            if let Some(row) = rows.next().await? {
                user_version = col_i64(&row, 0)?;
            }
        }
        if user_version == VERSION {
            return Ok(());
        }
        if user_version == 0 {
            self.conn.execute("BEGIN IMMEDIATE", ()).await?;
            let result: Result<(), TursoSessionError> = async {
                for ddl in V1_TABLES {
                    self.conn.execute(ddl, ()).await?;
                }
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    self.conn.execute("COMMIT", ()).await?;
                }
                Err(err) => {
                    let _ = self.conn.execute("ROLLBACK", ()).await;
                    return Err(err);
                }
            }
            user_version = 1;
        }
        if user_version == 1 {
            self.conn.execute("BEGIN IMMEDIATE", ()).await?;
            let result: Result<(), TursoSessionError> = async {
                for ddl in V2_MIGRATIONS {
                    self.conn.execute(ddl, ()).await?;
                }
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    self.conn.execute("COMMIT", ()).await?;
                }
                Err(err) => {
                    let _ = self.conn.execute("ROLLBACK", ()).await;
                    return Err(err);
                }
            }
            user_version = 2;
        }
        if user_version == VERSION {
            self.conn
                .execute(&format!("PRAGMA user_version = {VERSION}"), ())
                .await?;
        }
        Ok(())
    }

    #[cfg(feature = "encrypted-storage")]
    async fn checkpoint_if_file(&self) {
        if !self.is_memory {
            let _ = self
                .conn
                .execute("PRAGMA wal_checkpoint(TRUNCATE)", ())
                .await;
        }
    }

    #[cfg(feature = "encrypted-storage")]
    async fn reencrypt_all(
        &mut self,
        old_key: &SecretKey,
        new_key: &SecretKey,
    ) -> Result<(), TursoSessionError> {
        let mut dc_rows = Vec::new();
        {
            let mut rows = self
                .conn
                .query(
                    "SELECT dc_id, auth_key FROM dc_option WHERE auth_key IS NOT NULL",
                    (),
                )
                .await?;
            while let Some(row) = rows.next().await? {
                let dc_id = col_i64(&row, 0)? as i32;
                if let Some(blob) = col_opt_blob(&row, 1)? {
                    let raw = match open_auth_key(old_key, dc_id, &blob)? {
                        OpenedAuthKey::Key { bytes, .. } => bytes,
                        OpenedAuthKey::InvalidLength(len) => {
                            return Err(TursoSessionError::InvalidAuthKeyLength(len));
                        }
                    };
                    let resealed = seal_auth_key(new_key, dc_id, &raw)?;
                    dc_rows.push((dc_id, resealed));
                }
            }
        }

        let mut peer_rows = Vec::new();
        {
            let mut rows = self
                .conn
                .query(
                    "SELECT peer_id, hash, sealed_hash FROM peer_info \
                     WHERE hash IS NOT NULL OR sealed_hash IS NOT NULL",
                    (),
                )
                .await?;
            while let Some(row) = rows.next().await? {
                let peer_id = col_i64(&row, 0)?;
                let plain_hash = col_opt_i64(&row, 1)?;
                let sealed_hash = col_opt_blob(&row, 2)?;
                let hash = open_peer_hash(old_key, peer_id, plain_hash, sealed_hash.as_deref())?;
                let (new_plain, new_sealed) = seal_peer_hash(new_key, peer_id, hash)?;
                peer_rows.push((peer_id, new_plain, new_sealed));
            }
        }

        self.conn.execute("BEGIN IMMEDIATE", ()).await?;
        let result: Result<(), TursoSessionError> = async {
            for (dc_id, blob) in dc_rows {
                self.conn
                    .execute(
                        "UPDATE dc_option SET auth_key = ?1 WHERE dc_id = ?2",
                        params![Value::Blob(blob), i64::from(dc_id)],
                    )
                    .await?;
            }
            for (peer_id, plain_hash, sealed_hash) in peer_rows {
                let plain_val = plain_hash.map_or(Value::Null, Value::Integer);
                let sealed_val = sealed_hash.map_or(Value::Null, Value::Blob);
                self.conn
                    .execute(
                        "UPDATE peer_info SET hash = ?1, sealed_hash = ?2 WHERE peer_id = ?3",
                        params![plain_val, sealed_val, peer_id],
                    )
                    .await?;
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => {
                self.conn.execute("COMMIT", ()).await?;
                self.encryption_key = new_key.clone();
                self.checkpoint_if_file().await;
                Ok(())
            }
            Err(err) => {
                let _ = self.conn.execute("ROLLBACK", ()).await;
                Err(err)
            }
        }
    }

    async fn load_peer(&self, peer: PeerId) -> Result<Option<PeerInfo>, TursoSessionError> {
        #[cfg(feature = "encrypted-storage")]
        {
            let mut rows = if let Some(peer_id) = peer.bot_api_dialog_id() {
                self.conn
                    .query(
                        "SELECT peer_id, hash, sealed_hash, subtype FROM peer_info WHERE peer_id = ?1 LIMIT 1",
                        params![peer_id],
                    )
                    .await?
            } else {
                self.conn
                    .query(
                        "SELECT peer_id, hash, sealed_hash, subtype FROM peer_info WHERE subtype & ?1 LIMIT 1",
                        params![PeerSubtype::UserSelf as i64],
                    )
                    .await?
            };
            match rows.next().await? {
                None => Ok(None),
                Some(row) => {
                    let peer_id = col_i64(&row, 0)?;
                    let plain_hash = col_opt_i64(&row, 1)?;
                    let sealed_hash = col_opt_blob(&row, 2)?;
                    let subtype = col_opt_i64(&row, 3)?;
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
            let mut rows = if let Some(peer_id) = peer.bot_api_dialog_id() {
                self.conn
                    .query(
                        "SELECT peer_id, hash, subtype FROM peer_info WHERE peer_id = ?1 LIMIT 1",
                        params![peer_id],
                    )
                    .await?
            } else {
                self.conn
                    .query(
                        "SELECT peer_id, hash, subtype FROM peer_info WHERE subtype & ?1 LIMIT 1",
                        params![PeerSubtype::UserSelf as i64],
                    )
                    .await?
            };
            match rows.next().await? {
                None => Ok(None),
                Some(row) => {
                    let peer_id = col_i64(&row, 0)?;
                    let hash = col_opt_i64(&row, 1)?;
                    let subtype = col_opt_i64(&row, 2)?;
                    Ok(Some(decode_peer_info(peer, peer_id, hash, subtype)))
                }
            }
        }
    }
}

impl TursoSession {
    /// Open a connection to the Turso database at `path` (or `":memory:"`),
    /// creating one if it doesn't exist.
    pub async fn open<P: AsRef<Path>>(path: P) -> Result<Self, TursoSessionError> {
        #[cfg(feature = "encrypted-storage")]
        {
            Self::open_encrypted(path, SecretKey::empty()).await
        }
        #[cfg(not(feature = "encrypted-storage"))]
        {
            Self::open_internal(path.as_ref()).await
        }
    }

    /// Open a connection to the Turso database at `path` using `ChaCha20-Poly1305`
    /// AEAD encryption for stored auth keys and peer access hashes.
    ///
    /// If `key` is non-empty and the database contains legacy unencrypted rows,
    /// they are migrated to encrypted form in-place on open.
    #[cfg(feature = "encrypted-storage")]
    pub async fn open_encrypted<P: AsRef<Path>>(
        path: P,
        key: impl Into<SecretKey>,
    ) -> Result<Self, TursoSessionError> {
        Self::open_internal(path.as_ref(), key.into()).await
    }

    /// Rotates the encryption key for all stored auth keys and peer hashes in-place.
    #[cfg(feature = "encrypted-storage")]
    pub async fn rotate_encryption_key(
        &self,
        new_key: impl Into<SecretKey>,
    ) -> Result<(), TursoSessionError> {
        let new_key = new_key.into();
        let mut db = self.database.lock().await;
        let old_key = db.encryption_key.clone();
        db.reencrypt_all(&old_key, &new_key).await?;
        self.cache
            .lock()
            .map_err(|_| TursoSessionError::Poisoned)?
            .encrypted = !new_key.is_empty();
        Ok(())
    }

    /// Returns `true` when this session encrypts persisted secrets with a non-empty key.
    #[cfg(feature = "encrypted-storage")]
    pub fn is_encrypted(&self) -> Result<bool, TursoSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| TursoSessionError::Poisoned)?
            .encrypted)
    }

    async fn open_internal(
        path: &Path,
        #[cfg(feature = "encrypted-storage")] encryption_key: SecretKey,
    ) -> Result<Self, TursoSessionError> {
        let path_str = path.to_str().ok_or(TursoSessionError::InvalidPath)?;
        let db = Builder::new_local(path_str).build().await?;
        let conn = db.connect()?;
        restrict_file_permissions(path);

        #[cfg(feature = "encrypted-storage")]
        let mut turso_db = TursoDb {
            _db: db,
            conn,
            is_memory: path == Path::new(":memory:"),
            encryption_key: encryption_key.clone(),
        };
        #[cfg(not(feature = "encrypted-storage"))]
        let turso_db = TursoDb { _db: db, conn };
        turso_db.init().await?;

        let home_dc = {
            let mut rows = turso_db
                .conn
                .query("SELECT dc_id FROM dc_home LIMIT 1", ())
                .await?;
            match rows.next().await? {
                Some(row) => col_i64(&row, 0)? as i32,
                None => DEFAULT_DC,
            }
        };

        #[cfg(feature = "encrypted-storage")]
        let mut needs_encryption_migration = false;

        let mut dc_options = HashMap::new();
        {
            let mut rows = turso_db
                .conn
                .query("SELECT dc_id, ipv4, ipv6, auth_key FROM dc_option", ())
                .await?;
            while let Some(row) = rows.next().await? {
                let id = col_i64(&row, 0)? as i32;
                let ipv4 = col_text(&row, 1)?;
                let ipv6 = col_text(&row, 2)?;
                #[cfg(feature = "encrypted-storage")]
                let auth_key = match col_opt_blob(&row, 3)? {
                    None => None,
                    Some(bytes) => match open_auth_key(&turso_db.encryption_key, id, &bytes)? {
                        OpenedAuthKey::Key {
                            bytes,
                            was_legacy_plain,
                        } => {
                            if was_legacy_plain && !turso_db.encryption_key.is_empty() {
                                needs_encryption_migration = true;
                            }
                            Some(bytes)
                        }
                        OpenedAuthKey::InvalidLength(len) => {
                            return Err(TursoSessionError::InvalidAuthKeyLength(len));
                        }
                    },
                };
                #[cfg(not(feature = "encrypted-storage"))]
                let auth_key =
                    match col_opt_blob(&row, 3)? {
                        None => None,
                        Some(bytes) => Some(bytes.try_into().map_err(|v: Vec<u8>| {
                            TursoSessionError::InvalidAuthKeyLength(v.len())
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
        if !turso_db.encryption_key.is_empty() {
            let mut rows = turso_db
                .conn
                .query("SELECT 1 FROM peer_info WHERE hash IS NOT NULL LIMIT 1", ())
                .await?;
            if rows.next().await?.is_some() {
                needs_encryption_migration = true;
            }
            drop(rows);
            if needs_encryption_migration {
                let target_key = turso_db.encryption_key.clone();
                turso_db.reencrypt_all(&target_key, &target_key).await?;
            }
        }

        Ok(TursoSession {
            database: AsyncMutex::new(turso_db),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
                #[cfg(feature = "encrypted-storage")]
                encrypted: !encryption_key.is_empty(),
            }),
        })
    }
}

impl Session for TursoSession {
    type Error = TursoSessionError;

    fn home_dc_id(&self) -> Result<i32, TursoSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| TursoSessionError::Poisoned)?
            .home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), TursoSessionError>> {
        let ok = match self.cache.lock() {
            Err(_) => Err(TursoSessionError::Poisoned),
            Ok(mut x) => {
                x.home_dc = dc_id;
                Ok(())
            }
        };
        Box::pin(async move {
            ok?;
            let db = self.database.lock().await;
            db.conn.execute("BEGIN IMMEDIATE", ()).await?;
            let result: Result<(), TursoSessionError> = async {
                db.conn.execute("DELETE FROM dc_home", ()).await?;
                db.conn
                    .execute(
                        "INSERT INTO dc_home (dc_id) VALUES (?1)",
                        params![i64::from(dc_id)],
                    )
                    .await?;
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    db.conn.execute("COMMIT", ()).await?;
                    Ok(())
                }
                Err(err) => {
                    let _ = db.conn.execute("ROLLBACK", ()).await;
                    Err(err)
                }
            }
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, TursoSessionError> {
        Ok(self
            .cache
            .lock()
            .map_err(|_| TursoSessionError::Poisoned)?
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

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), TursoSessionError>> {
        let ok = match self.cache.lock() {
            Err(_) => Err(TursoSessionError::Poisoned),
            Ok(mut x) => {
                x.dc_options.insert(dc_option.id, dc_option.clone());
                Ok(())
            }
        };

        let dc_option = dc_option.clone();
        Box::pin(async move {
            ok?;
            let db = self.database.lock().await;
            #[cfg(feature = "encrypted-storage")]
            let auth_val = match dc_option.auth_key {
                Some(k) => Value::Blob(seal_auth_key(&db.encryption_key, dc_option.id, &k)?),
                None => Value::Null,
            };
            #[cfg(not(feature = "encrypted-storage"))]
            let auth_val = match dc_option.auth_key {
                Some(k) => Value::Blob(k.to_vec()),
                None => Value::Null,
            };
            db.conn
                .execute(
                    "INSERT OR REPLACE INTO dc_option (dc_id, ipv4, ipv6, auth_key) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        i64::from(dc_option.id),
                        dc_option.ipv4.to_string(),
                        dc_option.ipv6.to_string(),
                        auth_val,
                    ],
                )
                .await?;
            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, TursoSessionError>> {
        Box::pin(async move {
            let db = self.database.lock().await;
            db.load_peer(peer).await
        })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), TursoSessionError>> {
        Box::pin(async move {
            let db = self.database.lock().await;
            let peer = if let Some(mut existing) = db.load_peer(peer.id()).await? {
                existing.extend_info(&peer);
                existing
            } else {
                peer
            };
            let peer_id = peer.id().bot_api_dialog_id_unchecked();
            let subtype = encode_peer_subtype(&peer).map_or(Value::Null, Value::Integer);
            #[cfg(feature = "encrypted-storage")]
            {
                let (plain_hash, sealed_hash) =
                    seal_peer_hash(&db.encryption_key, peer_id, peer.auth().map(|a| a.hash()))?;
                let plain_val = plain_hash.map_or(Value::Null, Value::Integer);
                let sealed_val = sealed_hash.map_or(Value::Null, Value::Blob);
                db.conn
                    .execute(
                        "INSERT OR REPLACE INTO peer_info (peer_id, hash, sealed_hash, subtype) VALUES (?1, ?2, ?3, ?4)",
                        params![peer_id, plain_val, sealed_val, subtype],
                    )
                    .await?;
            }
            #[cfg(not(feature = "encrypted-storage"))]
            {
                let hash = peer
                    .auth()
                    .map_or(Value::Null, |a| Value::Integer(a.hash()));
                db.conn
                    .execute(
                        "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                        params![peer_id, hash, subtype],
                    )
                    .await?;
            }
            Ok(())
        })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), TursoSessionError>> {
        Box::pin(async move {
            let db = self.database.lock().await;
            let mut extended_peers = Vec::with_capacity(peers.len());
            for peer in peers {
                let merged = if let Some(mut existing) = db.load_peer(peer.id()).await? {
                    existing.extend_info(&peer);
                    existing
                } else {
                    peer
                };
                extended_peers.push(merged);
            }

            db.conn.execute("BEGIN IMMEDIATE", ()).await?;
            let result: Result<(), TursoSessionError> = async {
                for peer in extended_peers {
                    let peer_id = peer.id().bot_api_dialog_id_unchecked();
                    let subtype = encode_peer_subtype(&peer).map_or(Value::Null, Value::Integer);
                    #[cfg(feature = "encrypted-storage")]
                    {
                        let (plain_hash, sealed_hash) = seal_peer_hash(
                            &db.encryption_key,
                            peer_id,
                            peer.auth().map(|a| a.hash()),
                        )?;
                        let plain_val = plain_hash.map_or(Value::Null, Value::Integer);
                        let sealed_val = sealed_hash.map_or(Value::Null, Value::Blob);
                        db.conn
                            .execute(
                                "INSERT OR REPLACE INTO peer_info (peer_id, hash, sealed_hash, subtype) VALUES (?1, ?2, ?3, ?4)",
                                params![peer_id, plain_val, sealed_val, subtype],
                            )
                            .await?;
                    }
                    #[cfg(not(feature = "encrypted-storage"))]
                    {
                        let hash = peer.auth().map_or(Value::Null, |a| Value::Integer(a.hash()));
                        db.conn
                            .execute(
                                "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                                params![peer_id, hash, subtype],
                            )
                            .await?;
                    }
                }
                Ok(())
            }
            .await;
            match result {
                Ok(()) => {
                    db.conn.execute("COMMIT", ()).await?;
                    Ok(())
                }
                Err(err) => {
                    let _ = db.conn.execute("ROLLBACK", ()).await;
                    Err(err)
                }
            }
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, TursoSessionError>> {
        Box::pin(async move {
            let db = self.database.lock().await;
            let mut state = {
                let mut rows = db
                    .conn
                    .query("SELECT pts, qts, date, seq FROM update_state LIMIT 1", ())
                    .await?;
                match rows.next().await? {
                    Some(row) => UpdatesState {
                        pts: col_i64(&row, 0)? as i32,
                        qts: col_i64(&row, 1)? as i32,
                        date: col_i64(&row, 2)? as i32,
                        seq: col_i64(&row, 3)? as i32,
                        channels: Vec::new(),
                    },
                    None => UpdatesState::default(),
                }
            };

            let mut rows = db
                .conn
                .query("SELECT peer_id, pts FROM channel_state", ())
                .await?;
            while let Some(row) = rows.next().await? {
                state.channels.push(ChannelState {
                    id: col_i64(&row, 0)?,
                    pts: col_i64(&row, 1)? as i32,
                });
            }
            Ok(state)
        })
    }

    fn set_update_state(
        &self,
        update: UpdateState,
    ) -> BoxFuture<'_, Result<(), TursoSessionError>> {
        Box::pin(async move {
            let db = self.database.lock().await;
            db.conn.execute("BEGIN IMMEDIATE", ()).await?;
            let result: Result<(), TursoSessionError> = async {
                match update {
                    UpdateState::All(updates_state) => {
                        db.conn.execute("DELETE FROM update_state", ()).await?;
                        db.conn
                            .execute(
                                "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, ?2, ?3, ?4)",
                                params![
                                    i64::from(updates_state.pts),
                                    i64::from(updates_state.qts),
                                    i64::from(updates_state.date),
                                    i64::from(updates_state.seq),
                                ],
                            )
                            .await?;
                        db.conn.execute("DELETE FROM channel_state", ()).await?;
                        for channel in updates_state.channels {
                            db.conn
                                .execute(
                                    "INSERT INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                                    params![channel.id, i64::from(channel.pts)],
                                )
                                .await?;
                        }
                    }
                    UpdateState::Primary { pts, date, seq } => {
                        let updated = db
                            .conn
                            .execute(
                                "UPDATE update_state SET pts = ?1, date = ?2, seq = ?3",
                                params![i64::from(pts), i64::from(date), i64::from(seq)],
                            )
                            .await?;
                        if updated == 0 {
                            db.conn
                                .execute(
                                    "INSERT INTO update_state (pts, qts, date, seq) VALUES (?1, 0, ?2, ?3)",
                                    params![i64::from(pts), i64::from(date), i64::from(seq)],
                                )
                                .await?;
                        }
                    }
                    UpdateState::Secondary { qts } => {
                        let updated = db
                            .conn
                            .execute(
                                "UPDATE update_state SET qts = ?1",
                                params![i64::from(qts)],
                            )
                            .await?;
                        if updated == 0 {
                            db.conn
                                .execute(
                                    "INSERT INTO update_state (pts, qts, date, seq) VALUES (0, ?1, 0, 0)",
                                    params![i64::from(qts)],
                                )
                                .await?;
                        }
                    }
                    UpdateState::Channel { id, pts } => {
                        db.conn
                            .execute(
                                "INSERT OR REPLACE INTO channel_state (peer_id, pts) VALUES (?1, ?2)",
                                params![id, i64::from(pts)],
                            )
                            .await?;
                    }
                }
                Ok(())
            }
            .await;

            match result {
                Ok(()) => {
                    db.conn.execute("COMMIT", ()).await?;
                    Ok(())
                }
                Err(err) => {
                    let _ = db.conn.execute("ROLLBACK", ()).await;
                    Err(err)
                }
            }
        })
    }
}
