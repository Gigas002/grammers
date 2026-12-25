// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Shared SQL schema and peer encoding helpers for SQLite and Turso session storages.

use std::path::Path;

use crate::types::{ChannelKind, PeerAuth, PeerId, PeerInfo, PeerKind};

pub(crate) const VERSION: i64 = 1;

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
