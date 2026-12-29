use super::*;

#[test]
fn peer_id_constructors_round_trip_and_validate_ranges() {
    let user = PeerId::user(123_456).unwrap();
    assert_eq!(user.kind(), PeerKind::User);
    assert_eq!(user.bare_id(), Some(123_456));
    assert_eq!(user.bot_api_dialog_id(), Some(123_456));
    assert_eq!(PeerId::from_bot_api_dialog_id(123_456), Some(user));
    assert_eq!(user.to_string(), "123456");

    let chat = PeerId::chat(42).unwrap();
    assert_eq!(chat.kind(), PeerKind::Chat);
    assert_eq!(chat.bare_id(), Some(42));
    assert_eq!(chat.bot_api_dialog_id(), Some(-42));
    assert_eq!(PeerId::from_bot_api_dialog_id(-42), Some(chat));

    let channel = PeerId::channel(777).unwrap();
    assert_eq!(channel.kind(), PeerKind::Channel);
    assert_eq!(channel.bare_id(), Some(777));
    assert_eq!(channel.bot_api_dialog_id(), Some(-1_000_000_000_777));
    assert_eq!(
        PeerId::from_bot_api_dialog_id(-1_000_000_000_777),
        Some(channel)
    );

    // Monoforum channel range.
    let mono_id = 1_002_147_483_649;
    let mono = PeerId::channel(mono_id).unwrap();
    assert_eq!(mono.kind(), PeerKind::Channel);
    assert_eq!(mono.bare_id(), Some(mono_id));
    assert_eq!(
        PeerId::from_bot_api_dialog_id(mono.bot_api_dialog_id().unwrap()),
        Some(mono)
    );

    // Self user sentinel.
    let me = PeerId::self_user();
    assert_eq!(me.kind(), PeerKind::User);
    assert_eq!(me.bare_id(), None);
    assert_eq!(me.bot_api_dialog_id(), None);
    assert_eq!(me.to_string(), "<self-user>");

    // Out-of-range / hole rejections.
    assert!(PeerId::user(0).is_none());
    assert!(PeerId::user(-1).is_none());
    assert!(PeerId::chat(0).is_none());
    assert!(PeerId::channel(0).is_none());
    assert!(PeerId::from_bot_api_dialog_id(0).is_none());
    assert!(PeerId::from_bot_api_dialog_id(EMPTY_CHAT_ID).is_none());
    assert!(PeerId::from_bot_api_dialog_id(SELF_USER_ID.0).is_none());
}

#[test]
fn peer_id_kind_of_unknown_ranges() {
    for (id, kind) in [
        (0, PeerKind::User),
        (0xffffffffff + 1, PeerKind::User),
        (-1, PeerKind::Chat),
        (-1_000_000_000_000 - 997_852_516_352 - 1, PeerKind::Channel),
        (i64::MAX, PeerKind::User),
        (i64::MIN, PeerKind::Channel),
    ] {
        assert_eq!(PeerId(id).kind(), kind, "for {id}");
    }
}

#[test]
fn peer_auth_and_ambient_ref() {
    assert_eq!(PeerAuth::default().hash(), 0);
    assert_eq!(PeerAuth::from_hash(987654321).hash(), 987654321);

    let id = PeerId::user(7).unwrap();
    let ambient = id.to_ambient_ref();
    assert_eq!(ambient.id, id);
    assert_eq!(ambient.auth, PeerAuth::default());
}

#[test]
fn peer_info_extend_merges_and_rejects_mismatches() {
    let mut user = PeerInfo::User {
        id: 10,
        auth: None,
        bot: Some(false),
        is_self: None,
    };
    let update = PeerInfo::User {
        id: 10,
        auth: Some(PeerAuth::from_hash(55)),
        bot: None,
        is_self: Some(true),
    };
    assert!(user.extend_info(&update));
    assert_eq!(user.id(), PeerId::user(10).unwrap());
    assert_eq!(user.auth(), Some(PeerAuth::from_hash(55)));
    assert_eq!(
        user,
        PeerInfo::User {
            id: 10,
            auth: Some(PeerAuth::from_hash(55)),
            bot: Some(false),
            is_self: Some(true),
        }
    );

    // Different ID must not mutate.
    let other_user = PeerInfo::User {
        id: 11,
        auth: Some(PeerAuth::from_hash(99)),
        bot: Some(true),
        is_self: Some(false),
    };
    assert!(!user.extend_info(&other_user));
    assert_eq!(user.auth(), Some(PeerAuth::from_hash(55)));

    // Different kind must not mutate.
    let chat = PeerInfo::Chat { id: 10 };
    assert!(!user.extend_info(&chat));
    assert_eq!(chat.auth(), Some(PeerAuth::default()));

    // Channel extend merges auth and kind.
    let mut chan = PeerInfo::Channel {
        id: 500,
        auth: None,
        kind: None,
    };
    assert!(chan.extend_info(&PeerInfo::Channel {
        id: 500,
        auth: Some(PeerAuth::from_hash(777)),
        kind: Some(ChannelKind::Megagroup),
    }));
    assert_eq!(
        chan,
        PeerInfo::Channel {
            id: 500,
            auth: Some(PeerAuth::from_hash(777)),
            kind: Some(ChannelKind::Megagroup),
        }
    );
}
