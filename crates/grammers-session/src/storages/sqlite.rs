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

use rusqlite::{Connection, OptionalExtension, params};

use super::sql_common::{
    PeerSubtype, V1_TABLES, VERSION, decode_peer_info, encode_peer_subtype,
    restrict_file_permissions,
};
use crate::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use crate::{BoxFuture, DEFAULT_DC, KNOWN_DC_OPTIONS, Session};

struct Database(Connection);

struct Cache {
    pub home_dc: i32,
    pub dc_options: HashMap<i32, DcOption>,
}

/// SQLite-based storage backed by system `libsqlite3` (`rusqlite`). This is the recommended option.
pub struct SqliteSession {
    database: Mutex<Database>,
    cache: Mutex<Cache>,
}

#[derive(Debug)]
pub enum SqliteSessionError {
    Poisoned,
    AddrParse(AddrParseError),
    Sql(rusqlite::Error),
    InvalidAuthKeyLength(usize),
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

impl Database {
    fn init(&mut self, is_memory: bool) -> Result<(), SqliteSessionError> {
        if !is_memory {
            self.0.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 PRAGMA busy_timeout = 5000;",
            )?;
        }

        let mut user_version: i64 = self
            .0
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if user_version == VERSION {
            return Ok(());
        }

        if user_version == 0 {
            self.migrate_v0_to_v1()?;
            user_version += 1;
        }
        if user_version == VERSION {
            // Can't bind PRAGMA parameters, but `VERSION` is a compile-time constant.
            self.0
                .execute_batch(&format!("PRAGMA user_version = {VERSION};"))?;
        }
        Ok(())
    }

    fn migrate_v0_to_v1(&mut self) -> Result<(), SqliteSessionError> {
        let tx = self.0.transaction()?;
        for ddl in V1_TABLES {
            tx.execute(ddl, [])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn load_peer(&self, peer: PeerId) -> Result<Option<PeerInfo>, SqliteSessionError> {
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<PeerInfo> {
            let peer_id: i64 = row.get(0)?;
            let hash: Option<i64> = row.get(1)?;
            let subtype: Option<i64> = row.get(2)?;
            Ok(decode_peer_info(peer, peer_id, hash, subtype))
        };

        let result = if let Some(peer_id) = peer.bot_api_dialog_id() {
            self.0
                .query_row(
                    "SELECT peer_id, hash, subtype FROM peer_info WHERE peer_id = ?1 LIMIT 1",
                    params![peer_id],
                    map_row,
                )
                .optional()?
        } else {
            self.0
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

impl SqliteSession {
    /// Open a connection to the SQLite database at `path`,
    /// creating one if it doesn't exist.
    pub async fn open<P: AsRef<Path>>(path: P) -> Result<Self, SqliteSessionError> {
        let path = path.as_ref();
        let is_memory = path == Path::new(":memory:");
        let conn = if is_memory {
            Connection::open_in_memory()?
        } else {
            Connection::open(path)?
        };
        restrict_file_permissions(path);

        let mut db = Database(conn);
        db.init(is_memory)?;

        let home_dc = db
            .0
            .query_row("SELECT dc_id FROM dc_home LIMIT 1", [], |row| {
                row.get::<_, i32>(0)
            })
            .optional()?
            .unwrap_or(DEFAULT_DC);

        let mut dc_options = HashMap::new();
        {
            let mut stmt = db
                .0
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
                let auth_key = match auth_key {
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

        Ok(SqliteSession {
            database: Mutex::new(db),
            cache: Mutex::new(Cache {
                home_dc,
                dc_options,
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
            let tx = db.0.transaction()?;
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
            db.0.execute(
                "INSERT OR REPLACE INTO dc_option (dc_id, ipv4, ipv6, auth_key) VALUES (?1, ?2, ?3, ?4)",
                params![
                    dc_option.id,
                    dc_option.ipv4.to_string(),
                    dc_option.ipv6.to_string(),
                    dc_option.auth_key.map(|k| k.to_vec()),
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
        Box::pin(async move {
            let db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            let peer = if let Some(mut existing_peer) = db.load_peer(peer.id())? {
                existing_peer.extend_info(&peer);
                existing_peer
            } else {
                peer
            };
            let peer_id = peer.id().bot_api_dialog_id_unchecked();
            let hash = peer.auth().map(|a| a.hash());
            let subtype = encode_peer_subtype(&peer);
            db.0.execute(
                "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                params![peer_id, hash, subtype],
            )?;
            Ok(())
        })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), SqliteSessionError>> {
        Box::pin(async move {
            let mut db = self
                .database
                .lock()
                .map_err(|_| SqliteSessionError::Poisoned)?;
            let mut extended_peers = Vec::with_capacity(peers.len());
            for peer in peers {
                let merged = if let Some(mut existing) = db.load_peer(peer.id())? {
                    existing.extend_info(&peer);
                    existing
                } else {
                    peer
                };
                extended_peers.push(merged);
            }

            let tx = db.0.transaction()?;
            {
                let mut stmt = tx.prepare(
                    "INSERT OR REPLACE INTO peer_info (peer_id, hash, subtype) VALUES (?1, ?2, ?3)",
                )?;
                for peer in extended_peers {
                    let peer_id = peer.id().bot_api_dialog_id_unchecked();
                    let hash = peer.auth().map(|a| a.hash());
                    let subtype = encode_peer_subtype(&peer);
                    stmt.execute(params![peer_id, hash, subtype])?;
                }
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
                .0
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

            let mut stmt = db.0.prepare("SELECT peer_id, pts FROM channel_state")?;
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
            let tx = db.0.transaction()?;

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
                    let updated = tx.execute(
                        "UPDATE update_state SET qts = ?1",
                        params![qts],
                    )?;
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
