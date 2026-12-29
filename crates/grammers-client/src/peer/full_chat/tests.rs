// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types::{self as tl, Serializable};

use super::*;
use crate::test_server;
use crate::test_server::raw::{channel, from_fields, no_flags, notify_settings, text};

async fn full(change: impl FnOnce(&mut tl::types::ChannelFull)) -> FullChat {
    let client = test_server::client(|_, _| unreachable!()).await;
    let peers = client.build_peer_map(Vec::new(), vec![channel(5)]).await;
    let zeros = 0i32.to_bytes();
    let mut bots = Vec::<tl::enums::BotInfo>::new().to_bytes();
    bots.extend(&zeros); // pts
    let raw = from_fields::<tl::types::ChannelFull, _>(&[
        no_flags(),
        no_flags(),
        5i64.to_bytes(),
        text("about"),
        zeros.repeat(3),
        tl::enums::Photo::from(tl::types::PhotoEmpty { id: 0 }).to_bytes(),
        notify_settings(),
        bots,
    ]);
    let tl::enums::ChatFull::ChannelFull(mut raw) = raw else {
        panic!("not a channel: {raw:?}")
    };
    change(&mut raw);
    FullChat::new(raw.into(), peers).unwrap()
}

#[tokio::test]
async fn what_is_missing_is_empty() {
    let chat = full(|_| {}).await;
    assert_eq!(chat.members_count(), None);
    assert_eq!(chat.admins_count(), None);
    assert_eq!(chat.join_requests_count(), 0);
    assert_eq!(chat.invite_link(), None);
    assert_eq!(chat.linked_chat(), None);
    assert_eq!(chat.migrated_from(), None);
    assert_eq!(chat.slow_mode(), None);
    assert!(!chat.is_archived() && !chat.can_view_members() && !chat.is_history_hidden());
    assert!(chat.bot_commands().is_empty());
}

#[tokio::test]
async fn everything_in_the_profile_can_be_read() {
    let chat = full(|raw| {
        raw.participants_count = Some(100);
        raw.admins_count = Some(-1);
        raw.online_count = Some(10);
        raw.folder_id = Some(1);
        raw.linked_chat_id = Some(6);
        raw.migrated_from_chat_id = Some(7);
        raw.migrated_from_max_id = Some(8);
        raw.slowmode_seconds = Some(30);
        raw.pinned_msg_id = Some(9);
        raw.exported_invite = Some(
            tl::types::ChatInviteExported {
                revoked: false,
                permanent: true,
                request_needed: false,
                link: "https://t.me/+a".to_owned(),
                admin_id: 1,
                date: 0,
                start_date: None,
                expire_date: None,
                usage_limit: None,
                usage: None,
                requested: None,
                subscription_expired: None,
                title: None,
                subscription_pricing: None,
            }
            .into(),
        );
    })
    .await;
    assert_eq!(chat.members_count(), Some(100));
    // It isn't trusted to be positive.
    assert_eq!(chat.admins_count(), Some(0));
    assert_eq!(chat.online_count(), Some(10));
    assert!(chat.is_archived());
    assert_eq!(chat.linked_chat(), Some(PeerId::channel_unchecked(6)));
    let before = (PeerId::chat_unchecked(7), Some(8));
    assert_eq!(chat.migrated_from(), Some(before));
    assert_eq!(chat.slow_mode(), Some(Duration::from_secs(30)));
    assert_eq!(chat.pinned_message_id(), Some(9));
    assert_eq!(chat.invite_link(), Some("https://t.me/+a"));
}
