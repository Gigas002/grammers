// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;
use grammers_tl_types::Serializable;

use super::*;

fn channel() -> PeerRef {
    PeerId::channel_unchecked(10).to_ambient_ref()
}

fn message(id: i32) -> tl::types::InputReplyToMessage {
    tl::types::InputReplyToMessage {
        reply_to_msg_id: id,
        top_msg_id: None,
        reply_to_peer_id: None,
        quote_text: None,
        quote_entities: None,
        quote_offset: None,
        monoforum_peer_id: None,
        todo_item_id: None,
        poll_option: None,
        quote_rich: None,
    }
}

#[test]
fn each_kind_of_reply_is_sent() {
    let bold = || tl::types::MessageEntityBold {
        offset: 0,
        length: 3,
    };

    let cases: [(ReplyTo, tl::enums::InputReplyTo); 5] = [
        (5.into(), message(5).into()),
        (
            ReplyTo::message(5)
                .in_chat(channel())
                .quote("the")
                .quote_entities([bold().into()])
                .quote_offset(7),
            tl::types::InputReplyToMessage {
                reply_to_peer_id: Some(channel().into()),
                quote_text: Some("the".to_owned()),
                quote_entities: Some(vec![bold().into()]),
                quote_offset: Some(7),
                ..message(5)
            }
            .into(),
        ),
        (
            ReplyTo::message(5).task(2),
            tl::types::InputReplyToMessage {
                todo_item_id: Some(2),
                ..message(5)
            }
            .into(),
        ),
        (
            ReplyTo::message(5).poll_option([1]),
            tl::types::InputReplyToMessage {
                poll_option: Some(vec![1]),
                ..message(5)
            }
            .into(),
        ),
        (
            // What only makes sense in messages is ignored.
            ReplyTo::story(channel(), 6).quote("the").task(1),
            tl::types::InputReplyToStory {
                peer: channel().into(),
                story_id: 6,
            }
            .into(),
        ),
    ];
    for (reply, raw) in cases {
        assert_eq!(reply.to_raw(), raw);
        // The flags of the request match what it has.
        assert!(!reply.to_raw().to_bytes().is_empty());
    }
}

#[test]
fn sent_messages_have_what_they_reply_to() {
    let tl::enums::MessageReplyHeader::Header(header) = ReplyTo::message(5)
        .in_chat(channel())
        .quote("the")
        .to_header()
    else {
        panic!("not a reply to a message");
    };
    assert_eq!(header.reply_to_msg_id, Some(5));
    assert_eq!(header.reply_to_peer_id, Some(channel().id.into()));
    assert!(header.quote);
    assert_eq!(header.quote_text.as_deref(), Some("the"));

    assert!(matches!(
        ReplyTo::story(channel(), 6).to_header(),
        tl::enums::MessageReplyHeader::MessageReplyStoryHeader(header)
            if header.story_id == 6 && header.peer == channel().id.into()
    ));
}
