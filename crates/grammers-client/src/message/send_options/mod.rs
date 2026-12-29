// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::ReplyTo;

// https://github.com/telegramdesktop/tdesktop/blob/e7fbcce9d9f0a8944eb2c34e74bd01b8776cb891/Telegram/SourceFiles/data/data_scheduled_messages.h#L52
const SCHEDULE_ONCE_ONLINE: i32 = 0x7ffffffe;

/// The topic of a forum with all the messages that aren't in any other.
const GENERAL_TOPIC: i32 = 1;

/// How messages are sent, whatever they contain.
///
/// # Examples
///
/// ```
/// use grammers_client::message::{InputMessage, SendOptions};
///
/// let options = SendOptions::new().topic(5).silent(true);
/// let message = InputMessage::new().text("Good night!").options(options);
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendOptions {
    pub(crate) background: bool,
    pub(crate) clear_draft: bool,
    pub(crate) silent: bool,
    pub(crate) protected: bool,
    pub(crate) update_sticker_sets: bool,
    pub(crate) allow_paid_broadcast: bool,
    pub(crate) reply_to: Option<ReplyTo>,
    pub(crate) topic: Option<i32>,
    pub(crate) schedule_date: Option<i32>,
    pub(crate) repeat_period: Option<i32>,
    pub(crate) send_as: Option<PeerRef>,
    pub(crate) effect: Option<i64>,
    pub(crate) paid_stars: Option<i64>,
}

impl SendOptions {
    /// The options that messages have by default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to "send this message as a background message".
    ///
    /// This description is taken from <https://core.telegram.org/method/messages.sendMessage>.
    pub fn background(mut self, background: bool) -> Self {
        self.background = background;
        self
    }

    /// Whether the draft in this peer, if any, should be cleared.
    pub fn clear_draft(mut self, clear_draft: bool) -> Self {
        self.clear_draft = clear_draft;
        self
    }

    /// Whether to not notify people.
    pub fn silent(mut self, silent: bool) -> Self {
        self.silent = silent;
        self
    }

    /// Whether to not let the messages be forwarded or saved.
    ///
    /// Only bots can choose it for each message.
    pub fn protected(mut self, protected: bool) -> Self {
        self.protected = protected;
        self
    }

    /// Whether to move the set of the sticker or custom emoji that is sent to the top of the
    /// installed ones.
    pub fn update_sticker_sets(mut self, update_sticker_sets: bool) -> Self {
        self.update_sticker_sets = update_sticker_sets;
        self
    }

    /// Whether to pay Telegram Stars for sending messages faster than the usual limits allow.
    ///
    /// Only bots can do it.
    pub fn allow_paid_broadcast(mut self, allow_paid_broadcast: bool) -> Self {
        self.allow_paid_broadcast = allow_paid_broadcast;
        self
    }

    /// What the messages reply to.
    pub fn reply<R: Into<ReplyTo>>(mut self, reply_to: R) -> Self {
        self.reply_to = Some(reply_to.into());
        self
    }

    /// The topic to send the messages to, in a forum or in the chat with a bot that has them.
    ///
    /// It can also be the identifier of the first message of a thread, such as the comments of a post
    /// in a channel.
    pub fn topic(mut self, topic_id: i32) -> Self {
        self.topic = Some(topic_id);
        self
    }

    /// If set to a distant enough future time, the messages won't be sent immediately,
    /// and instead they will be scheduled to be automatically sent at a later time.
    ///
    /// This scheduling is done server-side, and may not be accurate to the second.
    ///
    /// Bot accounts cannot schedule messages.
    pub fn schedule_date(mut self, schedule_date: Option<SystemTime>) -> Self {
        self.schedule_date = schedule_date.map(|t| {
            t.duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i32)
                .unwrap_or(0)
        });
        self
    }

    /// Schedule the messages to be sent once the person comes online.
    ///
    /// This only works in private chats, and only if the person has their
    /// last seen visible.
    ///
    /// Bot accounts cannot schedule messages.
    pub fn schedule_once_online(mut self) -> Self {
        self.schedule_date = Some(SCHEDULE_ONCE_ONLINE);
        self
    }

    /// Schedules the message again after it's sent, to repeat it with this period.
    ///
    /// It needs Telegram Premium and a scheduled date, and doesn't work with albums. The period can
    /// only be of 1, 7, 14, 30, 91, 182 or 365 days.
    pub fn repeat(mut self, period: Duration) -> Self {
        self.repeat_period = Some(period.as_secs().try_into().unwrap_or(i32::MAX));
        self
    }

    /// Sends the messages in the name of this channel or group, instead of yours.
    pub fn send_as<C: Into<PeerRef>>(mut self, peer: C) -> Self {
        self.send_as = Some(peer.into());
        self
    }

    /// The identifier of the animated effect that the message is shown with.
    ///
    /// This only works in private chats.
    pub fn effect(mut self, id: i64) -> Self {
        self.effect = Some(id);
        self
    }

    /// The Telegram Stars that you agree to pay for each message, if the chat requires it.
    pub fn paid_stars(mut self, stars: i64) -> Self {
        self.paid_stars = Some(stars);
        self
    }

    /// The topic, unless it's the one where messages go when there's none.
    pub(crate) fn raw_topic(&self) -> Option<i32> {
        self.topic.filter(|&topic| topic != GENERAL_TOPIC)
    }

    /// What the message replies to, which also says in which topic it is.
    ///
    /// Topics are threads that start with a message, so messages in them that reply to nothing else
    /// reply to that one. Bots don't have it in their private chats.
    pub(crate) fn raw_reply_to(
        &self,
        topics_have_message: bool,
    ) -> Option<tl::enums::InputReplyTo> {
        let mut reply_to = match (&self.reply_to, self.raw_topic()) {
            (Some(reply_to), _) => reply_to.to_raw(),
            (None, Some(topic)) if topics_have_message => ReplyTo::message(topic).to_raw(),
            (None, Some(_)) => ReplyTo::message(0).to_raw(),
            (None, None) => return None,
        };
        if let tl::enums::InputReplyTo::Message(message) = &mut reply_to {
            message.top_msg_id = self
                .raw_topic()
                .filter(|&topic| topic != message.reply_to_msg_id);
        }
        Some(reply_to)
    }

    /// What a draft replies to. Unlike in messages, the topic is always said, and there's nothing else
    /// if it only is in a topic. Drafts can't reply to stories.
    #[cfg(feature = "drafts")]
    pub(crate) fn raw_draft_reply_to(&self) -> Option<tl::enums::InputReplyTo> {
        let topic = self.raw_topic();
        let reply_to = match self.reply_to.as_ref().map(ReplyTo::to_raw) {
            Some(tl::enums::InputReplyTo::Message(message)) => message.into(),
            _ => topic.map(|_| ReplyTo::message(0).to_raw())?,
        };
        let tl::enums::InputReplyTo::Message(mut message) = reply_to else {
            return None;
        };
        message.top_msg_id = topic;
        Some(message.into())
    }

    /// The reply and topic as they're received in the message that was sent.
    pub(crate) fn reply_header(&self) -> Option<tl::enums::MessageReplyHeader> {
        let topic = self.raw_topic();
        let mut header = match (&self.reply_to, topic) {
            (Some(reply_to), _) => reply_to.to_header(),
            (None, Some(topic)) => ReplyTo::message(topic).to_header(),
            (None, None) => return None,
        };
        if let tl::enums::MessageReplyHeader::Header(header) = &mut header {
            header.forum_topic = topic.is_some();
            header.reply_to_top_id = topic.filter(|_| header.reply_to_msg_id != topic);
        }
        Some(header)
    }
}

#[cfg(test)]
mod tests;
