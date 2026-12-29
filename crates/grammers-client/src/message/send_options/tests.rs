// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;

use super::*;

/// The replied message and the topic that are sent.
fn reply_and_topic(options: SendOptions, topics_have_message: bool) -> Option<(i32, Option<i32>)> {
    options
        .raw_reply_to(topics_have_message)
        .map(|reply| match reply {
            tl::enums::InputReplyTo::Message(message) => {
                (message.reply_to_msg_id, message.top_msg_id)
            }
            _ => panic!("not a reply to a message"),
        })
}

#[test]
fn topics_are_sent_as_telegram_expects_them() {
    let new = SendOptions::new;

    assert_eq!(reply_and_topic(new(), true), None);
    assert_eq!(reply_and_topic(new().reply(7), true), Some((7, None)));
    assert_eq!(reply_and_topic(new().topic(5), true), Some((5, None)));
    assert_eq!(
        reply_and_topic(new().topic(5).reply(7), true),
        Some((7, Some(5)))
    );
    assert_eq!(
        reply_and_topic(new().topic(5).reply(5), true),
        Some((5, None))
    );
    // Messages are in the "General" topic if they aren't in any other.
    assert_eq!(reply_and_topic(new().topic(1), true), None);
    assert_eq!(
        reply_and_topic(new().topic(1).reply(7), true),
        Some((7, None))
    );
    // Private chats of bots.
    assert_eq!(reply_and_topic(new().topic(5), false), Some((0, Some(5))));
    assert_eq!(
        reply_and_topic(new().topic(5).reply(7), false),
        Some((7, Some(5)))
    );
}

#[test]
fn sent_messages_have_their_topic() {
    let header = |options: SendOptions| {
        options.reply_header().map(|header| match header {
            tl::enums::MessageReplyHeader::Header(header) => (
                header.reply_to_msg_id,
                header.reply_to_top_id,
                header.forum_topic,
            ),
            _ => panic!("not a reply to a message"),
        })
    };
    let new = SendOptions::new;

    assert_eq!(header(new()), None);
    assert_eq!(header(new().reply(7)), Some((Some(7), None, false)));
    assert_eq!(header(new().topic(5)), Some((Some(5), None, true)));
    assert_eq!(
        header(new().topic(5).reply(7)),
        Some((Some(7), Some(5), true))
    );
}

#[test]
fn stories_have_no_topic() {
    let peer = PeerId::user_unchecked(1).to_ambient_ref();
    let story = ReplyTo::story(peer, 2);
    let options = SendOptions::new().reply(story.clone()).topic(5);
    assert_eq!(options.raw_reply_to(true), Some(story.to_raw()));
}

#[test]
fn periods_that_do_not_fit_are_very_long() {
    let period = |period| SendOptions::new().repeat(period).repeat_period;
    assert_eq!(period(Duration::from_secs(86400)), Some(86400));
    assert_eq!(period(Duration::MAX), Some(i32::MAX));
}
