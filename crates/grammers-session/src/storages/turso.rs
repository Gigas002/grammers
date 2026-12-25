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

use tokio::sync::Mutex as AsyncMutex;
use turso::{Builder, Connection, Database, Row, Value, params};

use super::sql_common::{
    PeerSubtype, V1_TABLES, VERSION, decode_peer_info, encode_peer_subtype,
    restrict_file_permissions,
};
use crate::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use crate::{BoxFuture, DEFAULT_DC, KNOWN_DC_OPTIONS, Session};

struct TursoDb {
    _db: Database,
    conn: Connection,
}

struct Cache {
    pub home_dc: i32,
    pub dc_options: HashMap<i32, DcOption>,
}

/// Experimental pure-Rust SQLite-compatible storage backed by `turso`.
pub struct TursoSession {
    database: AsyncMutex<TursoDb>,
    cache: Mutex<Cache>,
}

#[derive(Debug)]
pub enum TursoSessionError {
    Poisoned,
    AddrParse(AddrParseError),
    Sql(turso::Error),
    InvalidPath,
    InvalidAuthKeyLength(usize),
    UnexpectedColumnType(&'static str),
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
            user_version += 1;
        }
        if user_version == VERSION {
            self.conn
                .execute(&format!("PRAGMA user_version = {VERSION}"), ())
                .await?;
        }
        Ok(())
    }

    async fn load_peer(&self, peer: PeerId) -> Result<Option<PeerInfo>, TursoSessionError> {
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

impl TursoSession {
    /// Open a connection to the Turso database at `path` (or `":memory:"`),
    /// creating one if it doesn't exist.
    pub async fn open<P: AsRef<Path>>(path: P) -> Result<Self, TursoSessionError> {
        let path = path.as_ref();
        let path_str = path.to_str().ok_or(TursoSessionError::InvalidPath)?;
        let db = Builder::new_local(path_str).build().await?;
        let conn = db.connect()?;
        restrict_file_permissions(path);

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

        Ok(TursoSession {
            database: AsyncMutex::new(turso_db),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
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
            let hash = peer
                .auth()
                .map_or(Value::Null, |a| Value::Integer(a.hash()));
            let subtype = encode_peer_subtype(&peer).map_or(Value::Null, Value::Integer);
            db.conn
                .execute(
                    "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                    params![peer_id, hash, subtype],
                )
                .await?;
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
                    let hash = peer.auth().map_or(Value::Null, |a| Value::Integer(a.hash()));
                    let subtype = encode_peer_subtype(&peer).map_or(Value::Null, Value::Integer);
                    db.conn
                        .execute(
                            "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                            params![peer_id, hash, subtype],
                        )
                        .await?;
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
