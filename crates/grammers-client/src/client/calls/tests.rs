// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::{PeerAuth, PeerId, PeerRef};
use grammers_tl_types::{self as tl, Deserializable, Serializable};

use super::{
    CallDiscardReason, CallProtocol, GroupCallInfo, GroupCallJoinOptions, GroupCallParticipantInfo,
    GroupCallRef, GroupCallStreamRtmpUrl, PhoneCallRef, PhoneCallState,
    build_join_group_call_request,
};

fn sample_protocol() -> tl::enums::PhoneCallProtocol {
    tl::types::PhoneCallProtocol {
        udp_p2p: true,
        udp_reflector: true,
        min_layer: 65,
        max_layer: 93,
        library_versions: vec!["4.0.0".to_owned()],
    }
    .into()
}

#[test]
fn phone_call_state_decodes_all_variants_and_refs() {
    let empty = PhoneCallState::from(tl::enums::PhoneCall::Empty(tl::types::PhoneCallEmpty {
        id: 1,
    }));
    assert_eq!(empty.id(), 1);
    assert_eq!(empty.call_ref(), None);

    let active = PhoneCallState::from(tl::enums::PhoneCall::Call(tl::types::PhoneCall {
        p2p_allowed: true,
        video: true,
        conference_supported: true,
        id: 10,
        access_hash: 20,
        date: 100,
        admin_id: 1,
        participant_id: 2,
        g_a_or_b: vec![0xAA; 4],
        key_fingerprint: 999,
        protocol: sample_protocol(),
        connections: Vec::new(),
        start_date: 105,
        custom_parameters: Some(
            tl::types::DataJson {
                data: r#"{"ice":true}"#.to_owned(),
            }
            .into(),
        ),
    }));
    assert_eq!(active.id(), 10);
    assert_eq!(
        active.call_ref(),
        Some(PhoneCallRef {
            id: 10,
            access_hash: 20,
        })
    );
    match active {
        PhoneCallState::Active(c) => {
            assert!(c.video);
            assert!(c.conference_supported);
            assert_eq!(c.custom_parameters.as_deref(), Some(r#"{"ice":true}"#));
        }
        other => panic!("expected Active, got {other:?}"),
    }

    let discarded = PhoneCallState::from(tl::enums::PhoneCall::Discarded(
        tl::types::PhoneCallDiscarded {
            need_rating: true,
            need_debug: false,
            video: false,
            id: 10,
            reason: Some(
                tl::types::PhoneCallDiscardReasonMigrateConferenceCall {
                    slug: "conf-slug".to_owned(),
                }
                .into(),
            ),
            duration: Some(42),
        },
    ));
    assert_eq!(discarded.call_ref(), None);
    match discarded {
        PhoneCallState::Discarded {
            reason, duration, ..
        } => {
            assert_eq!(
                reason,
                Some(CallDiscardReason::MigrateConferenceCall {
                    slug: "conf-slug".to_owned(),
                })
            );
            assert_eq!(duration, Some(42));
        }
        other => panic!("expected Discarded, got {other:?}"),
    }
}

#[test]
fn protocol_and_discard_reason_round_trip() {
    let proto = CallProtocol {
        udp_p2p: true,
        udp_reflector: false,
        min_layer: 65,
        max_layer: 92,
        library_versions: vec!["5.0".to_owned()],
    };
    let raw: tl::enums::PhoneCallProtocol = proto.clone().into();
    assert_eq!(CallProtocol::from(raw), proto);

    for reason in [
        CallDiscardReason::Missed,
        CallDiscardReason::Disconnect,
        CallDiscardReason::Hangup,
        CallDiscardReason::Busy,
        CallDiscardReason::MigrateConferenceCall {
            slug: "abc".to_owned(),
        },
    ] {
        let raw: tl::enums::PhoneCallDiscardReason = reason.clone().into();
        assert_eq!(CallDiscardReason::from(raw), reason);
    }
}

#[test]
fn group_call_decoding_and_tde2e_join_request() {
    let info = GroupCallInfo::from(tl::enums::GroupCall::Call(tl::types::GroupCall {
        join_muted: true,
        can_change_join_muted: true,
        join_date_asc: false,
        schedule_start_subscribed: false,
        can_start_video: true,
        record_video_active: false,
        rtmp_stream: false,
        listeners_hidden: false,
        conference: true,
        creator: true,
        messages_enabled: true,
        can_change_messages_enabled: true,
        min: false,
        id: 77,
        access_hash: 88,
        participants_count: 3,
        title: Some("Standup".to_owned()),
        stream_dc_id: Some(2),
        record_start_date: None,
        schedule_date: None,
        unmuted_video_count: Some(1),
        unmuted_video_limit: 30,
        version: 4,
        invite_link: Some("https://t.me/+call".to_owned()),
        send_paid_messages_stars: None,
        default_send_as: None,
    }));
    assert_eq!(
        info.call_ref(),
        GroupCallRef::Call {
            id: 77,
            access_hash: 88,
        }
    );

    let participant = GroupCallParticipantInfo::from(tl::enums::GroupCallParticipant::Participant(
        tl::types::GroupCallParticipant {
            muted: false,
            left: false,
            can_self_unmute: true,
            just_joined: false,
            versioned: true,
            min: false,
            muted_by_you: false,
            volume_by_admin: false,
            is_self: true,
            video_joined: false,
            peer: tl::types::PeerUser { user_id: 99 }.into(),
            date: 1000,
            active_date: Some(1005),
            source: 12345,
            volume: Some(10_000),
            about: None,
            raise_hand_rating: None,
            video: None,
            presentation: None,
            paid_stars_total: None,
        },
    ));
    assert_eq!(participant.peer_id, PeerId::user(99).expect("valid user"));
    assert!(participant.is_self);
    assert_eq!(participant.source, 12345);

    let mut opts = GroupCallJoinOptions::new(r#"{"ufrag":"x"}"#);
    opts.muted = true;
    opts.public_key = Some([0x11; 32]);
    opts.block = Some(vec![1, 2, 3, 4]);
    let join_as = PeerRef {
        id: PeerId::user(99).expect("valid user"),
        auth: PeerAuth::from_hash(0),
    };
    let mut without_block = opts.clone();
    without_block.block = None;
    let req = build_join_group_call_request(
        GroupCallRef::Slug("conf".to_owned()),
        join_as,
        without_block,
    );
    assert_eq!(
        tl::functions::phone::JoinGroupCall::from_boxed_bytes(&req.to_bytes()).as_ref(),
        Ok(&req)
    );

    let req = build_join_group_call_request(GroupCallRef::Slug("conf".to_owned()), join_as, opts);
    assert!(req.muted);
    assert_eq!(req.public_key, Some([0x11; 32]));
    assert_eq!(req.block, Some(vec![1, 2, 3, 4]));
    assert!(matches!(req.call, tl::enums::InputGroupCall::Slug(_)));

    let rtmp = GroupCallStreamRtmpUrl {
        url: "rtmps://dc2.rtmp.t.me/s/".to_owned(),
        key: "super-secret-stream-key".to_owned(),
    };
    let dbg = format!("{rtmp:?}");
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains("super-secret-stream-key"));
}
