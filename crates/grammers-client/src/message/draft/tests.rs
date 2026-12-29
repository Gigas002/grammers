// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;

use super::*;

fn raw(text: &str) -> tl::types::DraftMessage {
    tl::types::DraftMessage {
        no_webpage: false,
        invert_media: false,
        reply_to: None,
        message: text.to_owned(),
        entities: None,
        date: 1000,
        media: None,
        effect: None,
        suggested_post: None,
        rich_message: None,
        ai_style: None,
    }
}

fn draft(raw: tl::types::DraftMessage) -> Draft {
    Draft::from_raw(raw.into()).unwrap()
}

#[test]
fn removed_drafts_are_none() {
    let raw = tl::types::DraftMessageEmpty {
        date: Some(5),
        ai_style: None,
    };
    assert_eq!(Draft::from_raw(raw.into()), None);
}

#[test]
fn a_draft_becomes_the_message_that_was_written() {
    let draft = draft(raw("plain"));
    assert_eq!(draft.text(), "plain");
    assert_eq!(draft.date().as_second(), 1000);
    assert_eq!((draft.reply_to(), draft.topic()), (None, None));
    let message = draft.to_input();
    assert!(message.link_preview && !message.invert_media);
    assert_eq!(message.text, "plain");
    assert_eq!(message.options, Default::default());
}

#[test]
fn replies_and_topics_are_kept() {
    let channel = PeerId::channel_unchecked(10).to_ambient_ref();
    let reply = ReplyTo::message(7)
        .in_chat(channel)
        .quote("quote")
        .quote_offset(3)
        .task(4)
        .poll_option([5]);
    let options = crate::message::SendOptions::new().topic(6).effect(8);

    let mut in_topic = raw("");
    in_topic.reply_to = options.raw_draft_reply_to();
    let in_topic = draft(in_topic);
    assert_eq!((in_topic.reply_to(), in_topic.topic()), (None, Some(6)));

    let options = options.reply(reply.clone());
    let mut both = raw("");
    both.reply_to = options.raw_draft_reply_to();
    both.effect = Some(8);
    let both = draft(both);
    assert_eq!((both.reply_to(), both.topic()), (Some(reply), Some(6)));
    assert_eq!(both.to_input().options, options);
}

#[test]
fn unknown_replies_are_ignored() {
    let tl::enums::InputReplyTo::Message(message) = ReplyTo::message(7).to_raw() else {
        unreachable!()
    };
    let nowhere = tl::types::InputReplyToMessage {
        reply_to_peer_id: Some(tl::enums::InputPeer::Empty),
        ..message
    };
    let mut raw = raw("");
    for reply_to in [
        nowhere.into(),
        tl::types::InputReplyToEphemeralMessage { id: 1 }.into(),
    ] {
        raw.reply_to = Some(reply_to);
        assert_eq!(draft(raw.clone()).reply_to(), None);
    }
}

#[test]
fn rich_messages_can_be_sent_again() {
    let mut raw = raw("");
    raw.rich_message = Some(
        tl::types::RichMessage {
            rtl: true,
            part: false,
            blocks: vec![tl::enums::PageBlock::Divider],
            photos: vec![
                tl::types::PhotoEmpty { id: 1 }.into(),
                crate::test_server::raw::photo(2),
            ],
            documents: vec![tl::types::DocumentEmpty { id: 3 }.into()],
        }
        .into(),
    );
    let Some(tl::enums::InputRichMessage::Message(rich)) = draft(raw).to_input().rich_message
    else {
        panic!("the rich message was lost")
    };
    assert!(rich.rtl);
    assert_eq!(rich.blocks, [tl::enums::PageBlock::Divider]);
    let photos = rich.photos.unwrap();
    assert!(matches!(&photos[..], [tl::enums::InputPhoto::Photo(photo)] if photo.id == 2));
    assert_eq!(rich.documents, Some(vec![]));
}
