// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::*;

fn user_peer(id: i64) -> tl::enums::Peer {
    tl::enums::Peer::User(tl::types::PeerUser { user_id: id })
}

fn channel_peer(id: i64) -> tl::enums::Peer {
    tl::enums::Peer::Channel(tl::types::PeerChannel { channel_id: id })
}

#[test]
fn decodes_all_desktop_state_sync_update_variants() {
    // 1. DraftMessage
    let draft = tl::enums::Update::DraftMessage(tl::types::UpdateDraftMessage {
        peer: user_peer(10),
        top_msg_id: Some(7),
        saved_peer_id: None,
        draft: tl::enums::DraftMessage::Message(tl::types::DraftMessage {
            no_webpage: false,
            invert_media: false,
            reply_to: None,
            message: "work in progress".into(),
            entities: None,
            date: 1_700_000_000,
            effect: None,
            suggested_post: None,
            media: None,
            rich_message: None,
            ai_style: None,
        }),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&draft),
        Some(DesktopUpdate::DraftMessage {
            peer: PeerId::user_unchecked(10),
            top_msg_id: Some(7),
            text: Some("work in progress".into()),
            reply_to_msg_id: None,
            date: Some(1_700_000_000),
        })
    );

    // 2. DialogPinned & PinnedDialogs
    let pin = tl::enums::Update::DialogPinned(tl::types::UpdateDialogPinned {
        pinned: true,
        folder_id: Some(0),
        peer: tl::enums::DialogPeer::Peer(tl::types::DialogPeer {
            peer: channel_peer(20),
        }),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&pin),
        Some(DesktopUpdate::DialogPinned {
            target: DialogTarget::Peer(PeerId::channel_unchecked(20)),
            folder_id: Some(0),
            pinned: true,
        })
    );

    let pins = tl::enums::Update::PinnedDialogs(tl::types::UpdatePinnedDialogs {
        folder_id: Some(1),
        order: Some(vec![tl::enums::DialogPeer::Folder(
            tl::types::DialogPeerFolder { folder_id: 1 },
        )]),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&pins),
        Some(DesktopUpdate::PinnedDialogs {
            folder_id: Some(1),
            order: Some(vec![DialogTarget::Folder(1)]),
        })
    );

    // 3. FolderPeers
    let folders = tl::enums::Update::FolderPeers(tl::types::UpdateFolderPeers {
        folder_peers: vec![tl::enums::FolderPeer::Peer(tl::types::FolderPeer {
            peer: user_peer(11),
            folder_id: 1,
        })],
        pts: 5,
        pts_count: 1,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&folders),
        Some(DesktopUpdate::FolderPeers {
            peers: vec![(PeerId::user_unchecked(11), 1)],
        })
    );

    // 4. ReadHistoryInbox / Outbox (both dialog and channel)
    let read_in = tl::enums::Update::ReadChannelInbox(tl::types::UpdateReadChannelInbox {
        folder_id: Some(0),
        channel_id: 30,
        max_id: 99,
        still_unread_count: 2,
        pts: 10,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&read_in),
        Some(DesktopUpdate::ReadHistoryInbox {
            peer: PeerId::channel_unchecked(30),
            max_id: 99,
            still_unread_count: 2,
            folder_id: Some(0),
            top_msg_id: None,
        })
    );

    let read_out = tl::enums::Update::ReadHistoryOutbox(tl::types::UpdateReadHistoryOutbox {
        peer: user_peer(12),
        max_id: 44,
        pts: 11,
        pts_count: 1,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&read_out),
        Some(DesktopUpdate::ReadHistoryOutbox {
            peer: PeerId::user_unchecked(12),
            max_id: 44,
        })
    );

    // 5. DialogUnreadMark, NotifySettings, PeerBlocked
    let unread_mark = tl::enums::Update::DialogUnreadMark(tl::types::UpdateDialogUnreadMark {
        unread: true,
        peer: tl::enums::DialogPeer::Peer(tl::types::DialogPeer {
            peer: user_peer(13),
        }),
        saved_peer_id: None,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&unread_mark),
        Some(DesktopUpdate::DialogUnreadMark {
            target: DialogTarget::Peer(PeerId::user_unchecked(13)),
            unread: true,
        })
    );

    let notify = tl::enums::Update::NotifySettings(tl::types::UpdateNotifySettings {
        peer: tl::enums::NotifyPeer::NotifyChats,
        notify_settings: tl::enums::PeerNotifySettings::Settings(tl::types::PeerNotifySettings {
            show_previews: Some(false),
            silent: Some(true),
            mute_until: Some(i32::MAX),
            ios_sound: None,
            android_sound: None,
            other_sound: None,
            stories_muted: None,
            stories_hide_sender: None,
            stories_ios_sound: None,
            stories_android_sound: None,
            stories_other_sound: None,
        }),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&notify),
        Some(DesktopUpdate::NotifySettings {
            target: NotifyTarget::Chats,
            mute_until: Some(i32::MAX),
            silent: Some(true),
            show_previews: Some(false),
        })
    );

    let blocked = tl::enums::Update::PeerBlocked(tl::types::UpdatePeerBlocked {
        blocked: true,
        blocked_my_stories_from: false,
        peer_id: user_peer(14),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&blocked),
        Some(DesktopUpdate::PeerBlocked {
            peer: PeerId::user_unchecked(14),
            blocked: true,
            blocked_my_stories_from: false,
        })
    );

    // 6. UserStatus, Typing, Reactions, PinnedMessages, NewAuthorization, ChatMeta, ForumTopics
    let status = tl::enums::Update::UserStatus(tl::types::UpdateUserStatus {
        user_id: 15,
        status: tl::enums::UserStatus::Online(tl::types::UserStatusOnline { expires: 12345 }),
    });
    assert!(matches!(
        DesktopUpdate::from_raw(&status),
        Some(DesktopUpdate::UserStatus { user_id: 15, .. })
    ));

    let typing = tl::enums::Update::ChannelUserTyping(tl::types::UpdateChannelUserTyping {
        channel_id: 31,
        top_msg_id: Some(3),
        from_id: user_peer(16),
        action: tl::enums::SendMessageAction::SendMessageTypingAction,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&typing),
        Some(DesktopUpdate::UserTyping {
            peer: PeerId::channel_unchecked(31),
            from: PeerId::user_unchecked(16),
            top_msg_id: Some(3),
            action: tl::enums::SendMessageAction::SendMessageTypingAction,
        })
    );

    let pinned_msgs =
        tl::enums::Update::PinnedChannelMessages(tl::types::UpdatePinnedChannelMessages {
            pinned: true,
            channel_id: 32,
            messages: vec![100, 101],
            pts: 20,
            pts_count: 1,
        });
    assert_eq!(
        DesktopUpdate::from_raw(&pinned_msgs),
        Some(DesktopUpdate::PinnedMessages {
            peer: PeerId::channel_unchecked(32),
            pinned: true,
            messages: vec![100, 101],
        })
    );

    let auth = tl::enums::Update::NewAuthorization(tl::types::UpdateNewAuthorization {
        unconfirmed: true,
        hash: 999,
        date: Some(1_700_000_100),
        device: Some("Linux".into()),
        location: Some("Tokyo".into()),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&auth),
        Some(DesktopUpdate::NewAuthorization {
            hash: 999,
            unconfirmed: true,
            date: Some(1_700_000_100),
            device: Some("Linux".into()),
            location: Some("Tokyo".into()),
        })
    );

    let meta = tl::enums::Update::Channel(tl::types::UpdateChannel { channel_id: 33 });
    assert_eq!(
        DesktopUpdate::from_raw(&meta),
        Some(DesktopUpdate::ChatMetaChanged {
            peer: PeerId::channel_unchecked(33),
        })
    );

    let topic_pin = tl::enums::Update::PinnedForumTopic(tl::types::UpdatePinnedForumTopic {
        pinned: true,
        peer: channel_peer(34),
        topic_id: 5,
    });
    assert_eq!(
        DesktopUpdate::from_raw(&topic_pin),
        Some(DesktopUpdate::PinnedForumTopic {
            peer: PeerId::channel_unchecked(34),
            topic_id: 5,
            pinned: true,
        })
    );

    let topic_order = tl::enums::Update::PinnedForumTopics(tl::types::UpdatePinnedForumTopics {
        peer: channel_peer(34),
        order: Some(vec![5, 2, 1]),
    });
    assert_eq!(
        DesktopUpdate::from_raw(&topic_order),
        Some(DesktopUpdate::PinnedForumTopics {
            peer: PeerId::channel_unchecked(34),
            order: Some(vec![5, 2, 1]),
        })
    );
}
