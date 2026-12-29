// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
use std::sync::atomic::{AtomicU64, Ordering};

use crate::storages::{MemorySession, erase};
#[cfg(feature = "sqlite-storage")]
use crate::storages::{SqliteSession, SqliteSessionError};
#[cfg(feature = "turso-storage")]
use crate::storages::{TursoSession, TursoSessionError};
use crate::types::{
    ChannelKind, ChannelState, DcOption, PeerAuth, PeerId, PeerInfo, PeerRef, UpdateState,
    UpdatesState,
};
use crate::{BoxFuture, DEFAULT_DC, KNOWN_DC_OPTIONS, Session};

#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
struct TempDbFile(PathBuf);

#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
impl TempDbFile {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "grammers-session-test-{tag}-{}-{id}.db",
            std::process::id()
        ));
        Self(path)
    }
}

#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
impl Drop for TempDbFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

async fn exercise_session<S: Session>(session: &S)
where
    S::Error: std::fmt::Debug,
{
    assert_eq!(session.home_dc_id().unwrap(), DEFAULT_DC);
    session.set_home_dc_id(DEFAULT_DC + 1).await.unwrap();
    assert_eq!(session.home_dc_id().unwrap(), DEFAULT_DC + 1);

    assert_eq!(
        session.dc_option(KNOWN_DC_OPTIONS[0].id).unwrap(),
        Some(KNOWN_DC_OPTIONS[0].clone())
    );
    let new_dc_option = DcOption {
        id: KNOWN_DC_OPTIONS
            .iter()
            .map(|dc_option| dc_option.id)
            .max()
            .unwrap()
            + 1,
        ipv4: SocketAddrV4::new(Ipv4Addr::from_bits(0), 1),
        ipv6: SocketAddrV6::new(Ipv6Addr::from_bits(0), 1, 0, 0),
        auth_key: Some([1; 256]),
    };
    assert_eq!(session.dc_option(new_dc_option.id).unwrap(), None);
    session.set_dc_option(&new_dc_option).await.unwrap();
    assert_eq!(
        session.dc_option(new_dc_option.id).unwrap(),
        Some(new_dc_option)
    );

    assert_eq!(session.peer(PeerId::self_user()).await.unwrap(), None);
    assert_eq!(session.peer(PeerId::user_unchecked(1)).await.unwrap(), None);
    let peer = PeerInfo::User {
        id: 1,
        auth: None,
        bot: Some(true),
        is_self: Some(true),
    };
    session.cache_peer(peer.clone()).await.unwrap();
    assert_eq!(
        session.peer(PeerId::self_user()).await.unwrap(),
        Some(peer.clone())
    );
    assert_eq!(
        session.peer(PeerId::user_unchecked(1)).await.unwrap(),
        Some(peer)
    );

    // Signing in with a different account.
    let new_self = PeerInfo::User {
        id: 2,
        auth: Some(PeerAuth::from_hash(-2)),
        bot: Some(false),
        is_self: Some(true),
    };
    session.cache_peer(new_self.clone()).await.unwrap();
    assert_eq!(
        session.peer(PeerId::self_user()).await.unwrap(),
        Some(new_self)
    );
    assert_eq!(
        session.peer_ref(PeerId::self_user()).await.unwrap(),
        Some(PeerRef {
            id: PeerId::user_unchecked(2),
            auth: PeerAuth::from_hash(-2),
        })
    );
    assert_eq!(
        session.peer(PeerId::user_unchecked(1)).await.unwrap(),
        Some(PeerInfo::User {
            id: 1,
            auth: None,
            bot: Some(true),
            is_self: Some(false),
        })
    );

    assert_eq!(
        session.peer(PeerId::channel_unchecked(1)).await.unwrap(),
        None
    );
    let peer = PeerInfo::Channel {
        id: 1,
        auth: Some(PeerAuth::from_hash(-1)),
        kind: Some(ChannelKind::Broadcast),
    };
    session.cache_peer(peer.clone()).await.unwrap();
    assert_eq!(
        session.peer(PeerId::channel_unchecked(1)).await.unwrap(),
        Some(peer)
    );

    let community = PeerInfo::Channel {
        id: 4,
        auth: Some(PeerAuth::from_hash(-4)),
        kind: Some(ChannelKind::Community),
    };
    session.cache_peer(community.clone()).await.unwrap();
    assert_eq!(
        session.peer(PeerId::channel_unchecked(4)).await.unwrap(),
        Some(community)
    );

    let peers = vec![
        PeerInfo::Channel {
            id: 2,
            auth: Some(PeerAuth::from_hash(-2)),
            kind: Some(ChannelKind::Megagroup),
        },
        PeerInfo::Channel {
            id: 3,
            auth: Some(PeerAuth::from_hash(-3)),
            kind: None,
        },
    ];
    session.cache_peers(peers.clone()).await.unwrap();
    for peer in &peers {
        assert_eq!(session.peer(peer.id()).await.unwrap().as_ref(), Some(peer));
    }

    // Updating a peer with `None` fields must preserve previously stored `Some` fields.
    let new_inserted_peers = vec![
        PeerInfo::Channel {
            id: 2,
            auth: None,
            kind: Some(ChannelKind::Broadcast),
        },
        PeerInfo::Channel {
            id: 3,
            auth: Some(PeerAuth::from_hash(-30)),
            kind: None,
        },
    ];
    session.cache_peers(new_inserted_peers).await.unwrap();
    assert_eq!(
        session.peer(PeerId::channel_unchecked(2)).await.unwrap(),
        Some(PeerInfo::Channel {
            id: 2,
            auth: Some(PeerAuth::from_hash(-2)),
            kind: Some(ChannelKind::Broadcast),
        })
    );
    assert_eq!(
        session.peer(PeerId::channel_unchecked(3)).await.unwrap(),
        Some(PeerInfo::Channel {
            id: 3,
            auth: Some(PeerAuth::from_hash(-30)),
            kind: None,
        })
    );

    // The same goes for those repeated in the same batch.
    let repeated_peers = [Some(PeerAuth::from_hash(-6)), None].map(|auth| PeerInfo::Channel {
        id: 6,
        auth,
        kind: Some(ChannelKind::Broadcast),
    });
    session.cache_peers(repeated_peers.to_vec()).await.unwrap();
    assert_eq!(
        session.peer(PeerId::channel_unchecked(6)).await.unwrap(),
        Some(repeated_peers[0].clone())
    );

    assert_eq!(
        session.updates_state().await.unwrap(),
        UpdatesState::default()
    );
    session
        .set_update_state(UpdateState::All(UpdatesState {
            pts: 1,
            qts: 2,
            date: 3,
            seq: 4,
            channels: vec![
                ChannelState { id: 5, pts: 6 },
                ChannelState { id: 7, pts: 8 },
            ],
        }))
        .await
        .unwrap();
    session
        .set_update_state(UpdateState::Primary {
            pts: 2,
            date: 4,
            seq: 5,
        })
        .await
        .unwrap();
    session
        .set_update_state(UpdateState::Secondary { qts: 3 })
        .await
        .unwrap();
    session
        .set_update_state(UpdateState::Channel { id: 7, pts: 9 })
        .await
        .unwrap();
    assert_eq!(
        session.updates_state().await.unwrap(),
        UpdatesState {
            pts: 2,
            qts: 3,
            date: 4,
            seq: 5,
            channels: vec![
                ChannelState { id: 5, pts: 6 },
                ChannelState { id: 7, pts: 9 },
            ],
        }
    );
}

/// Only accepts peers in batches.
struct BatchSession(MemorySession);

impl Session for BatchSession {
    type Error = <MemorySession as Session>::Error;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        self.0.home_dc_id()
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.0.set_home_dc_id(dc_id)
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        self.0.dc_option(dc_id)
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.0.set_dc_option(dc_option)
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        self.0.peer(peer)
    }

    fn cache_peer(&self, _peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        panic!("the batch was split")
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.0.cache_peers(peers)
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        self.0.updates_state()
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.0.set_update_state(update)
    }
}

#[test]
fn erased_session_caches_peers_in_batches() {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let session = erase(Arc::new(BatchSession(MemorySession::default())));
            let peers = [1, 2].map(|id| PeerInfo::Chat { id });
            session.cache_peers(peers.to_vec()).await.unwrap();
            for peer in peers {
                assert_eq!(session.peer(peer.id()).await.unwrap(), Some(peer));
            }
        });
}

#[test]
fn exercise_memory_session() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let session = MemorySession::default();
            exercise_session(&session).await;
        });
}

#[cfg(feature = "sqlite-storage")]
#[test]
fn exercise_sqlite_session_memory() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let session = SqliteSession::open(":memory:").await.unwrap();
            exercise_session(&session).await;
        });
}

#[cfg(feature = "sqlite-storage")]
#[test]
fn exercise_sqlite_session_cold_reopen() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let tmp = TempDbFile::new("sqlite");
            {
                let session = SqliteSession::open(&tmp.0).await.unwrap();
                exercise_session(&session).await;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&tmp.0).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "session db must have 0600 permissions");
            }
            let reopened = SqliteSession::open(&tmp.0).await.unwrap();
            assert_eq!(reopened.home_dc_id().unwrap(), DEFAULT_DC + 1);
            assert_eq!(
                reopened.updates_state().await.unwrap(),
                UpdatesState {
                    pts: 2,
                    qts: 3,
                    date: 4,
                    seq: 5,
                    channels: vec![
                        ChannelState { id: 5, pts: 6 },
                        ChannelState { id: 7, pts: 9 },
                    ],
                }
            );
            assert!(reopened.peer(PeerId::self_user()).await.unwrap().is_some());
        });
}

#[cfg(feature = "turso-storage")]
#[test]
fn exercise_turso_session_memory() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let session = TursoSession::open(":memory:").await.unwrap();
            exercise_session(&session).await;
        });
}

#[cfg(feature = "turso-storage")]
#[test]
fn exercise_turso_session_cold_reopen() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let tmp = TempDbFile::new("turso");
            {
                let session = TursoSession::open(&tmp.0).await.unwrap();
                exercise_session(&session).await;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&tmp.0).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "session db must have 0600 permissions");
            }
            let reopened = TursoSession::open(&tmp.0).await.unwrap();
            assert_eq!(reopened.home_dc_id().unwrap(), DEFAULT_DC + 1);
            assert_eq!(
                reopened.updates_state().await.unwrap(),
                UpdatesState {
                    pts: 2,
                    qts: 3,
                    date: 4,
                    seq: 5,
                    channels: vec![
                        ChannelState { id: 5, pts: 6 },
                        ChannelState { id: 7, pts: 9 },
                    ],
                }
            );
            assert!(reopened.peer(PeerId::self_user()).await.unwrap().is_some());
        });
}

#[test]
fn dc_option_debug_redacts_auth_key() {
    let opt = DcOption {
        id: 2,
        ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
        ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
        auth_key: Some([0xAB; 256]),
    };
    let dbg = format!("{opt:?}");
    assert!(dbg.contains("[REDACTED]"), "expected redaction in {dbg}");
    assert!(!dbg.contains("171"), "raw auth_key byte leaked in {dbg}");
}

#[cfg(all(
    feature = "encrypted-storage",
    any(feature = "sqlite-storage", feature = "turso-storage")
))]
fn assert_no_raw_bytes_on_disk(db_path: &std::path::Path, needle: &[u8], label: &str) {
    let mut checked = false;
    for suffix in ["", "-wal", "-shm"] {
        let candidate = PathBuf::from(format!("{}{suffix}", db_path.display()));
        if let Ok(bytes) = std::fs::read(&candidate) {
            checked = true;
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "plaintext {label} leaked in {}",
                candidate.display()
            );
        }
    }
    assert!(checked, "expected database file at {}", db_path.display());
}

#[cfg(all(feature = "sqlite-storage", feature = "encrypted-storage"))]
#[test]
fn sqlite_encrypted_session_hides_secrets_rotates_and_migrates() {
    use crate::storages::AeadError;

    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let tmp = TempDbFile::new("sqlite-encrypted");
            let auth_key = [0x5Au8; 256];
            let access_hash = 0x1122_3344_5566_7788_i64;
            let key_v1 = "sqlite-keychain-secret-v1";
            let key_v2 = "sqlite-keychain-secret-v2";

            // 1. Write encrypted auth_key and peer access_hash.
            {
                let session = SqliteSession::open_encrypted(&tmp.0, key_v1).await.unwrap();
                assert!(session.is_encrypted().unwrap());
                let dbg = format!("{session:?}");
                assert!(!dbg.contains(key_v1), "key leaked in Debug: {dbg}");
                assert!(dbg.contains("encrypted: true"), "{dbg}");

                let dc = DcOption {
                    id: 2,
                    ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
                    ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                    auth_key: Some(auth_key),
                };
                session.set_dc_option(&dc).await.unwrap();
                session
                    .cache_peer(PeerInfo::Channel {
                        id: 77,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Megagroup),
                    })
                    .await
                    .unwrap();
            }

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&tmp.0).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "encrypted session db must stay 0600");
            }
            assert_no_raw_bytes_on_disk(&tmp.0, &auth_key, "auth_key");
            assert_no_raw_bytes_on_disk(&tmp.0, &access_hash.to_le_bytes(), "peer access_hash");

            // 2. Reject wrong key and empty key.
            assert!(matches!(
                SqliteSession::open_encrypted(&tmp.0, "wrong-key").await,
                Err(SqliteSessionError::Crypto(AeadError::AeadFailed))
            ));
            assert!(matches!(
                SqliteSession::open(&tmp.0).await,
                Err(SqliteSessionError::Crypto(AeadError::MissingKey))
            ));

            // 3. Reopen with correct key, verify values, and rotate to key_v2.
            {
                let reopened = SqliteSession::open_encrypted(&tmp.0, key_v1).await.unwrap();
                assert_eq!(
                    reopened.dc_option(2).unwrap().unwrap().auth_key,
                    Some(auth_key)
                );
                assert_eq!(
                    reopened.peer(PeerId::channel_unchecked(77)).await.unwrap(),
                    Some(PeerInfo::Channel {
                        id: 77,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Megagroup),
                    })
                );
                reopened.rotate_encryption_key(key_v2).await.unwrap();
            }

            assert_no_raw_bytes_on_disk(&tmp.0, &auth_key, "auth_key after rotation");
            assert!(matches!(
                SqliteSession::open_encrypted(&tmp.0, key_v1).await,
                Err(SqliteSessionError::Crypto(AeadError::AeadFailed))
            ));
            let after_rotate = SqliteSession::open_encrypted(&tmp.0, key_v2).await.unwrap();
            assert_eq!(
                after_rotate.dc_option(2).unwrap().unwrap().auth_key,
                Some(auth_key)
            );
            assert_eq!(
                after_rotate
                    .peer(PeerId::channel_unchecked(77))
                    .await
                    .unwrap(),
                Some(PeerInfo::Channel {
                    id: 77,
                    auth: Some(PeerAuth::from_hash(access_hash)),
                    kind: Some(ChannelKind::Megagroup),
                })
            );
            drop(after_rotate);

            // 4. Legacy plaintext session migrates in-place when opened encrypted.
            let legacy = TempDbFile::new("sqlite-legacy-migrate");
            {
                let plain = SqliteSession::open(&legacy.0).await.unwrap();
                assert!(!plain.is_encrypted().unwrap());
                plain
                    .set_dc_option(&DcOption {
                        id: 2,
                        ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
                        ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                        auth_key: Some(auth_key),
                    })
                    .await
                    .unwrap();
                plain
                    .cache_peer(PeerInfo::Channel {
                        id: 99,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Broadcast),
                    })
                    .await
                    .unwrap();
            }
            {
                let migrated = SqliteSession::open_encrypted(&legacy.0, key_v1)
                    .await
                    .unwrap();
                assert!(migrated.is_encrypted().unwrap());
                assert_eq!(
                    migrated.dc_option(2).unwrap().unwrap().auth_key,
                    Some(auth_key)
                );
                assert_eq!(
                    migrated.peer(PeerId::channel_unchecked(99)).await.unwrap(),
                    Some(PeerInfo::Channel {
                        id: 99,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Broadcast),
                    })
                );
            }
            assert_no_raw_bytes_on_disk(&legacy.0, &auth_key, "migrated auth_key");
            assert_no_raw_bytes_on_disk(
                &legacy.0,
                &access_hash.to_le_bytes(),
                "migrated peer access_hash",
            );
            assert!(matches!(
                SqliteSession::open(&legacy.0).await,
                Err(SqliteSessionError::Crypto(AeadError::MissingKey))
            ));

            // 5. Tampered ciphertext in dc_option.auth_key is rejected.
            {
                let conn = rusqlite::Connection::open(&tmp.0).unwrap();
                let mut blob: Vec<u8> = conn
                    .query_row("SELECT auth_key FROM dc_option WHERE dc_id = 2", [], |r| {
                        r.get(0)
                    })
                    .unwrap();
                let last = blob.len() - 1;
                blob[last] ^= 0xFF;
                conn.execute(
                    "UPDATE dc_option SET auth_key = ?1 WHERE dc_id = 2",
                    rusqlite::params![blob],
                )
                .unwrap();
            }
            assert!(matches!(
                SqliteSession::open_encrypted(&tmp.0, key_v2).await,
                Err(SqliteSessionError::Crypto(AeadError::AeadFailed))
            ));
        });
}

#[cfg(all(feature = "turso-storage", feature = "encrypted-storage"))]
#[test]
fn turso_encrypted_session_hides_secrets_rotates_and_migrates() {
    use crate::storages::AeadError;

    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let tmp = TempDbFile::new("turso-encrypted");
            let auth_key = [0x6Bu8; 256];
            let access_hash = 0x2233_4455_6677_8899_i64;
            let key_v1 = "turso-keychain-secret-v1";
            let key_v2 = "turso-keychain-secret-v2";

            // 1. Write encrypted auth_key and peer access_hash.
            {
                let session = TursoSession::open_encrypted(&tmp.0, key_v1).await.unwrap();
                assert!(session.is_encrypted().unwrap());
                let dbg = format!("{session:?}");
                assert!(!dbg.contains(key_v1), "key leaked in Debug: {dbg}");
                assert!(dbg.contains("encrypted: true"), "{dbg}");

                let dc = DcOption {
                    id: 2,
                    ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
                    ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                    auth_key: Some(auth_key),
                };
                session.set_dc_option(&dc).await.unwrap();
                session
                    .cache_peer(PeerInfo::Channel {
                        id: 88,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Megagroup),
                    })
                    .await
                    .unwrap();
            }

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&tmp.0).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "encrypted session db must stay 0600");
            }
            assert_no_raw_bytes_on_disk(&tmp.0, &auth_key, "auth_key");
            assert_no_raw_bytes_on_disk(&tmp.0, &access_hash.to_le_bytes(), "peer access_hash");

            // 2. Reject wrong key and empty key.
            assert!(matches!(
                TursoSession::open_encrypted(&tmp.0, "wrong-key").await,
                Err(TursoSessionError::Crypto(AeadError::AeadFailed))
            ));
            assert!(matches!(
                TursoSession::open(&tmp.0).await,
                Err(TursoSessionError::Crypto(AeadError::MissingKey))
            ));

            // 3. Reopen, verify, rotate to key_v2, and verify old key fails.
            {
                let reopened = TursoSession::open_encrypted(&tmp.0, key_v1).await.unwrap();
                assert_eq!(
                    reopened.dc_option(2).unwrap().unwrap().auth_key,
                    Some(auth_key)
                );
                assert_eq!(
                    reopened.peer(PeerId::channel_unchecked(88)).await.unwrap(),
                    Some(PeerInfo::Channel {
                        id: 88,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Megagroup),
                    })
                );
                reopened.rotate_encryption_key(key_v2).await.unwrap();
            }

            assert_no_raw_bytes_on_disk(&tmp.0, &auth_key, "auth_key after rotation");
            assert!(matches!(
                TursoSession::open_encrypted(&tmp.0, key_v1).await,
                Err(TursoSessionError::Crypto(AeadError::AeadFailed))
            ));
            let after_rotate = TursoSession::open_encrypted(&tmp.0, key_v2).await.unwrap();
            assert_eq!(
                after_rotate.dc_option(2).unwrap().unwrap().auth_key,
                Some(auth_key)
            );
            assert_eq!(
                after_rotate
                    .peer(PeerId::channel_unchecked(88))
                    .await
                    .unwrap(),
                Some(PeerInfo::Channel {
                    id: 88,
                    auth: Some(PeerAuth::from_hash(access_hash)),
                    kind: Some(ChannelKind::Megagroup),
                })
            );
            drop(after_rotate);

            // 4. Legacy plaintext session migrates in-place when opened encrypted.
            let legacy = TempDbFile::new("turso-legacy-migrate");
            {
                let plain = TursoSession::open(&legacy.0).await.unwrap();
                assert!(!plain.is_encrypted().unwrap());
                plain
                    .set_dc_option(&DcOption {
                        id: 2,
                        ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
                        ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 443, 0, 0),
                        auth_key: Some(auth_key),
                    })
                    .await
                    .unwrap();
                plain
                    .cache_peer(PeerInfo::Channel {
                        id: 101,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Broadcast),
                    })
                    .await
                    .unwrap();
            }
            {
                let migrated = TursoSession::open_encrypted(&legacy.0, key_v1)
                    .await
                    .unwrap();
                assert!(migrated.is_encrypted().unwrap());
                assert_eq!(
                    migrated.dc_option(2).unwrap().unwrap().auth_key,
                    Some(auth_key)
                );
                assert_eq!(
                    migrated.peer(PeerId::channel_unchecked(101)).await.unwrap(),
                    Some(PeerInfo::Channel {
                        id: 101,
                        auth: Some(PeerAuth::from_hash(access_hash)),
                        kind: Some(ChannelKind::Broadcast),
                    })
                );
            }
            assert!(matches!(
                TursoSession::open(&legacy.0).await,
                Err(TursoSessionError::Crypto(AeadError::MissingKey))
            ));
        });
}

#[cfg(all(feature = "sqlite-storage", feature = "turso-storage"))]
#[test]
#[ignore = "performance benchmark; run with cargo test -p grammers-session --release --all-features -- --ignored --nocapture"]
fn bench_sqlite_vs_turso_session() {
    use std::time::Instant;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        let peers: Vec<PeerInfo> = (1..=1_000_i64)
            .map(|id| PeerInfo::Channel {
                id,
                auth: Some(PeerAuth::from_hash(id * 31)),
                kind: Some(ChannelKind::Megagroup),
            })
            .collect();

        // SQLite (rusqlite)
        let sqlite_tmp = TempDbFile::new("bench-sqlite");
        let sqlite = SqliteSession::open(&sqlite_tmp.0).await.unwrap();
        let t0 = Instant::now();
        sqlite.cache_peers(peers.clone()).await.unwrap();
        let sqlite_write_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        for id in 1..=1_000_i64 {
            assert!(
                sqlite
                    .peer(PeerId::channel_unchecked(id))
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        let sqlite_read_ms = t1.elapsed().as_secs_f64() * 1000.0;

        // Turso
        let turso_tmp = TempDbFile::new("bench-turso");
        let turso = TursoSession::open(&turso_tmp.0).await.unwrap();
        let t2 = Instant::now();
        turso.cache_peers(peers).await.unwrap();
        let turso_write_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t3 = Instant::now();
        for id in 1..=1_000_i64 {
            assert!(
                turso
                    .peer(PeerId::channel_unchecked(id))
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        let turso_read_ms = t3.elapsed().as_secs_f64() * 1000.0;

        println!(
            "BENCH grammers-session (1000 peers): SQLite write={sqlite_write_ms:.2}ms read={sqlite_read_ms:.2}ms | Turso write={turso_write_ms:.2}ms read={turso_read_ms:.2}ms"
        );
    });
}

/// Encrypts a plain session with enough data to leave old copies around, in many pages.
#[cfg(all(
    feature = "encrypted-storage",
    any(feature = "sqlite-storage", feature = "turso-storage")
))]
macro_rules! assert_encrypting_leaves_no_secrets {
    ($session:ident) => {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let tmp = TempDbFile::new(concat!("encrypt-", stringify!($session)));
                let dc_options = (1..=5).map(|id| DcOption {
                    id,
                    ipv4: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 443),
                    ipv6: SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 0),
                    auth_key: Some([0xA0 + id as u8; 256]),
                });
                let access_hash = |id| 0x1122_3344_5566_0000 + id;
                let peers = (1..=300)
                    .map(|id| PeerInfo::Channel {
                        id,
                        auth: Some(PeerAuth::from_hash(access_hash(id))),
                        kind: None,
                    })
                    .collect::<Vec<_>>();
                {
                    let plain = $session::open(&tmp.0).await.unwrap();
                    for dc_option in dc_options.clone().chain(dc_options.clone()) {
                        plain.set_dc_option(&dc_option).await.unwrap();
                    }
                    plain.cache_peers(peers.clone()).await.unwrap();
                }

                drop($session::open_encrypted(&tmp.0, "key").await.unwrap());

                for dc_option in dc_options.clone() {
                    let auth_key = dc_option.auth_key.unwrap();
                    assert_no_raw_bytes_on_disk(&tmp.0, &auth_key[..32], "auth_key");
                }
                for id in 1..=300 {
                    let bytes = access_hash(id).to_be_bytes();
                    assert_no_raw_bytes_on_disk(&tmp.0, &bytes, "peer access_hash");
                }
                let encrypted = $session::open_encrypted(&tmp.0, "key").await.unwrap();
                for dc_option in dc_options {
                    assert_eq!(encrypted.dc_option(dc_option.id).unwrap(), Some(dc_option));
                }
                for peer in peers {
                    assert_eq!(encrypted.peer(peer.id()).await.unwrap(), Some(peer));
                }
            });
    };
}

#[cfg(all(feature = "sqlite-storage", feature = "encrypted-storage"))]
#[test]
fn encrypting_sqlite_session_leaves_no_secrets() {
    assert_encrypting_leaves_no_secrets!(SqliteSession);
}

#[cfg(all(feature = "turso-storage", feature = "encrypted-storage"))]
#[test]
fn encrypting_turso_session_leaves_no_secrets() {
    assert_encrypting_leaves_no_secrets!(TursoSession);
}

#[cfg(feature = "sqlite-storage")]
async fn set_sqlite_version(path: &std::path::Path, version: i64) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.pragma_update(None, "user_version", version).unwrap();
}

#[cfg(feature = "turso-storage")]
async fn set_turso_version(path: &std::path::Path, version: i64) {
    let builder = turso::Builder::new_local(path.to_str().unwrap());
    let conn = builder.build().await.unwrap().connect().unwrap();
    let sql = format!("PRAGMA user_version = {version}");
    conn.execute(&sql, ()).await.unwrap();
}

/// Opens a session with a different version than the one it really has.
#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
macro_rules! open_with_version {
    ($session:ident, $set_version:ident, $version:expr) => {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let tmp = TempDbFile::new(concat!("version-", stringify!($session)));
                let peer = PeerInfo::Chat { id: 1 };
                {
                    let session = $session::open(&tmp.0).await.unwrap();
                    session.cache_peer(peer.clone()).await.unwrap();
                }
                $set_version(&tmp.0, $version).await;
                let session = $session::open(&tmp.0).await?;
                assert_eq!(session.peer(peer.id()).await.unwrap(), Some(peer));
                Ok(())
            })
    };
}

#[cfg(feature = "sqlite-storage")]
#[test]
fn sqlite_finishes_interrupted_migrations() {
    for version in [0, 1, 2] {
        let result: Result<(), SqliteSessionError> =
            open_with_version!(SqliteSession, set_sqlite_version, version);
        result.unwrap();
    }
}

#[cfg(feature = "turso-storage")]
#[test]
fn turso_finishes_interrupted_migrations() {
    for version in [0, 1, 2] {
        let result: Result<(), TursoSessionError> =
            open_with_version!(TursoSession, set_turso_version, version);
        result.unwrap();
    }
}

#[cfg(feature = "sqlite-storage")]
#[test]
fn sqlite_rejects_newer_versions() {
    let result: Result<(), SqliteSessionError> =
        open_with_version!(SqliteSession, set_sqlite_version, 99);
    assert!(matches!(
        result,
        Err(SqliteSessionError::UnsupportedVersion(99))
    ));
}

#[cfg(feature = "turso-storage")]
#[test]
fn turso_rejects_newer_versions() {
    let result: Result<(), TursoSessionError> =
        open_with_version!(TursoSession, set_turso_version, 99);
    assert!(matches!(
        result,
        Err(TursoSessionError::UnsupportedVersion(99))
    ));
}

/// Runs statements directly on the database, each with up to one blob.
#[cfg(all(feature = "sqlite-storage", feature = "encrypted-storage"))]
async fn execute_in_sqlite(path: &std::path::Path, statements: Vec<(String, Option<Vec<u8>>)>) {
    let conn = rusqlite::Connection::open(path).unwrap();
    for (sql, blob) in statements {
        conn.execute(&sql, rusqlite::params_from_iter(blob))
            .unwrap();
    }
}

#[cfg(all(feature = "turso-storage", feature = "encrypted-storage"))]
async fn execute_in_turso(path: &std::path::Path, statements: Vec<(String, Option<Vec<u8>>)>) {
    let builder = turso::Builder::new_local(path.to_str().unwrap());
    let conn = builder.build().await.unwrap().connect().unwrap();
    for (sql, blob) in statements {
        let params = blob.map(turso::Value::Blob).into_iter().collect::<Vec<_>>();
        conn.execute(&sql, params).await.unwrap();
    }
}

/// Opens a session that was encrypted when the passphrase was not stretched.
#[cfg(all(
    feature = "encrypted-storage",
    any(feature = "sqlite-storage", feature = "turso-storage")
))]
macro_rules! assert_old_encryption_is_replaced {
    ($session:ident, $error:ident, $execute:ident) => {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                use grammers_crypto::aead::{AeadError, EnvelopeFormat};

                use super::sql_common::{dc_auth_key_aad, peer_hash_aad};

                let tmp = TempDbFile::new(concat!("old-encryption-", stringify!($session)));
                let auth_key = [0x42; 256];
                let hash = 0x1122_3344_5566_7788;
                let dc_option = DcOption {
                    id: 2,
                    ipv4: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 443),
                    ipv6: SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 0),
                    auth_key: Some(auth_key),
                };
                let peer = PeerInfo::User {
                    id: 1,
                    auth: Some(PeerAuth::from_hash(hash)),
                    bot: Some(true),
                    is_self: Some(true),
                };
                {
                    let session = $session::open(&tmp.0).await.unwrap();
                    session.set_dc_option(&dc_option).await.unwrap();
                    session.cache_peer(peer.clone()).await.unwrap();
                }
                let seal = |aad: &[u8], secret: &[u8]| {
                    Some(
                        EnvelopeFormat::GRAMMERS_V1
                            .seal("passphrase", aad, secret)
                            .unwrap(),
                    )
                };
                let sealed_auth_key = seal(&dc_auth_key_aad(2), &auth_key);
                let sealed_hash = seal(&peer_hash_aad(1), &hash.to_le_bytes());
                $execute(
                    &tmp.0,
                    vec![
                        ("UPDATE dc_option SET auth_key = ?1".into(), sealed_auth_key),
                        (
                            "UPDATE peer_info SET hash = NULL, sealed_hash = ?1".into(),
                            sealed_hash,
                        ),
                        ("DROP TABLE encryption".into(), None),
                        ("PRAGMA user_version = 2".into(), None),
                    ],
                )
                .await;

                for (key, error) in [
                    ("wrong", AeadError::AeadFailed),
                    ("", AeadError::MissingKey),
                ] {
                    let result = $session::open_encrypted(&tmp.0, key).await;
                    assert!(matches!(result, Err($error::Crypto(e)) if e == error));
                }
                // The second time, it's already converted.
                for _ in 0..2 {
                    let session = $session::open_encrypted(&tmp.0, "passphrase")
                        .await
                        .unwrap();
                    assert_eq!(session.dc_option(2).unwrap().as_ref(), Some(&dc_option));
                    let saved = session.peer(PeerId::self_user()).await.unwrap();
                    assert_eq!(saved.as_ref(), Some(&peer));
                    drop(session);
                    assert_no_raw_bytes_on_disk(&tmp.0, b"GRMSKEY1", "old format");
                }
                let bytes = std::fs::read(&tmp.0).unwrap();
                assert!(bytes.windows(8).any(|window| window == b"GRMSKEY2"));

                // The parameters are not enough for another one, and are saved with every key.
                let session = $session::open_encrypted(&tmp.0, "passphrase")
                    .await
                    .unwrap();
                session.rotate_encryption_key("new").await.unwrap();
                drop(session);
                let result = $session::open_encrypted(&tmp.0, "passphrase").await;
                assert!(matches!(
                    result,
                    Err($error::Crypto(AeadError::AeadFailed))
                ));
                let session = $session::open_encrypted(&tmp.0, "new").await.unwrap();
                assert_eq!(session.dc_option(2).unwrap(), Some(dc_option));
            })
    };
}

#[cfg(all(feature = "sqlite-storage", feature = "encrypted-storage"))]
#[test]
fn old_encryption_of_sqlite_is_replaced() {
    assert_old_encryption_is_replaced!(SqliteSession, SqliteSessionError, execute_in_sqlite);
}

#[cfg(all(feature = "turso-storage", feature = "encrypted-storage"))]
#[test]
fn old_encryption_of_turso_is_replaced() {
    assert_old_encryption_is_replaced!(TursoSession, TursoSessionError, execute_in_turso);
}

#[cfg(all(
    feature = "encrypted-storage",
    any(feature = "sqlite-storage", feature = "turso-storage")
))]
#[test]
fn encryption_keys_are_outdated_with_other_parameters() {
    use grammers_crypto::aead::{SecretKey, StretchParams};

    use super::sql_common::{EncryptionKey, seal_auth_key};

    let key = |params| EncryptionKey::new(SecretKey::new("passphrase"), params).unwrap();
    let generated = EncryptionKey::generate(SecretKey::new("passphrase")).unwrap();
    assert!(!generated.is_outdated().unwrap());
    let params = generated.params().unwrap().clone();
    assert!(
        key(Some(StretchParams {
            iterations: 1,
            ..params
        }))
        .is_outdated()
        .unwrap()
    );

    // Without parameters, it's only good to read what older versions encrypted.
    let old = key(None);
    assert!(old.is_outdated().unwrap());
    assert!(seal_auth_key(&old, 2, &[0; 256]).is_err());

    let empty = EncryptionKey::generate(SecretKey::empty()).unwrap();
    assert!(empty.params().is_none() && !empty.is_outdated().unwrap());
}
