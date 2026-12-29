// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

/// What a message replies to: another message, a part of it, or a story.
///
/// # Examples
///
/// ```
/// # fn f(channel: grammers_session::types::PeerRef) {
/// use grammers_client::message::{InputMessage, ReplyTo};
///
/// // Quote a message of a channel in any chat.
/// let reply = ReplyTo::message(123).in_chat(channel).quote("the important part");
/// let message = InputMessage::new().text("I agree!").reply(reply);
/// # }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyTo(Target);

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Message(MessageTarget),
    Story { peer: PeerRef, id: i32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
struct MessageTarget {
    id: i32,
    /// Only if the message is in another chat.
    peer: Option<PeerRef>,
    quote: Option<String>,
    quote_entities: Option<Vec<tl::enums::MessageEntity>>,
    quote_offset: Option<i32>,
    task: Option<i32>,
    poll_option: Option<Vec<u8>>,
}

impl ReplyTo {
    /// Replies to the message with this identifier.
    ///
    /// The message is in the same chat, unless [`ReplyTo::in_chat`] is used as well.
    pub fn message(id: i32) -> Self {
        Self(Target::Message(MessageTarget {
            id,
            ..Default::default()
        }))
    }

    /// Replies to a story, in the chat with the one who posted it.
    pub fn story<C: Into<PeerRef>>(peer: C, id: i32) -> Self {
        Self(Target::Story {
            peer: peer.into(),
            id,
        })
    }

    fn with_message(mut self, change: impl FnOnce(&mut MessageTarget)) -> Self {
        if let Target::Message(message) = &mut self.0 {
            change(message);
        }
        self
    }

    /// The message is in this other chat, and not in the one that the reply is sent to.
    ///
    /// Has no effect on stories.
    pub fn in_chat<C: Into<PeerRef>>(self, peer: C) -> Self {
        self.with_message(|message| message.peer = Some(peer.into()))
    }

    /// Only replies to a part of the text, which has to be the same as in the message.
    ///
    /// Has no effect on stories.
    pub fn quote<T: Into<String>>(self, text: T) -> Self {
        self.with_message(|message| message.quote = Some(text.into()))
    }

    /// The formatting entities within the text of the quote. They have to be the same as in the
    /// message, although only bold, italic, underline, strikethrough, spoiler, custom emoji and dates
    /// count.
    ///
    /// Has no effect on stories.
    pub fn quote_entities<I>(self, entities: I) -> Self
    where
        I: IntoIterator<Item = tl::enums::MessageEntity>,
    {
        self.with_message(|message| message.quote_entities = Some(entities.into_iter().collect()))
    }

    /// Where the quote is in the message, in UTF-16 code units. It's only needed if the same text is
    /// there more than once, and doesn't have to be exact. [`find_quote`](super::find_quote) finds it.
    ///
    /// Has no effect on stories.
    pub fn quote_offset(self, offset: i32) -> Self {
        self.with_message(|message| message.quote_offset = Some(offset))
    }

    /// Only replies to the task with this identifier, in a message with a to-do list.
    ///
    /// Has no effect on stories.
    pub fn task(self, id: i32) -> Self {
        self.with_message(|message| message.task = Some(id))
    }

    /// Only replies to an option of the poll in the message.
    ///
    /// Has no effect on stories.
    pub fn poll_option<T: Into<Vec<u8>>>(self, option: T) -> Self {
        self.with_message(|message| message.poll_option = Some(option.into()))
    }

    /// Returns `None` if it's only a topic, or another kind of reply.
    #[cfg(feature = "drafts")]
    pub(crate) fn from_raw(raw: &tl::enums::InputReplyTo) -> Option<Self> {
        let to_ref = |peer: &tl::enums::InputPeer| match peer {
            tl::enums::InputPeer::Empty => None,
            peer => Some(PeerRef::from(peer)),
        };
        match raw {
            tl::enums::InputReplyTo::Message(message) if message.reply_to_msg_id != 0 => {
                let peer = match &message.reply_to_peer_id {
                    Some(peer) => Some(to_ref(peer)?),
                    None => None,
                };
                Some(Self(Target::Message(MessageTarget {
                    id: message.reply_to_msg_id,
                    peer,
                    quote: message.quote_text.clone(),
                    quote_entities: message.quote_entities.clone(),
                    quote_offset: message.quote_offset,
                    task: message.todo_item_id,
                    poll_option: message.poll_option.clone(),
                })))
            }
            tl::enums::InputReplyTo::Story(story) => {
                Some(Self::story(to_ref(&story.peer)?, story.story_id))
            }
            _ => None,
        }
    }

    /// The reply as it's sent in a request.
    pub(crate) fn to_raw(&self) -> tl::enums::InputReplyTo {
        match self.0.clone() {
            Target::Message(message) => tl::types::InputReplyToMessage {
                reply_to_msg_id: message.id,
                top_msg_id: None,
                reply_to_peer_id: message.peer.map(Into::into),
                quote_text: message.quote,
                quote_entities: message.quote_entities,
                quote_offset: message.quote_offset,
                monoforum_peer_id: None,
                todo_item_id: message.task,
                poll_option: message.poll_option,
                quote_rich: None,
            }
            .into(),
            Target::Story { peer, id } => tl::types::InputReplyToStory {
                peer: peer.into(),
                story_id: id,
            }
            .into(),
        }
    }

    /// The reply as it's received in the message that was sent.
    pub(crate) fn to_header(&self) -> tl::enums::MessageReplyHeader {
        match self.0.clone() {
            Target::Message(message) => tl::types::MessageReplyHeader {
                reply_to_scheduled: false,
                forum_topic: false,
                quote: message.quote.is_some(),
                reply_to_ephemeral: false,
                reply_to_msg_id: Some(message.id),
                reply_to_peer_id: message.peer.map(|peer| peer.id.into()),
                reply_from: None,
                reply_media: None,
                reply_to_top_id: None,
                quote_text: message.quote,
                quote_entities: message.quote_entities,
                quote_offset: message.quote_offset,
                todo_item_id: message.task,
                poll_option: message.poll_option,
                quote_rich: None,
            }
            .into(),
            Target::Story { peer, id } => tl::types::MessageReplyStoryHeader {
                peer: peer.id.into(),
                story_id: id,
            }
            .into(),
        }
    }
}

/// Replies to the message with this identifier, in the same chat.
impl From<i32> for ReplyTo {
    fn from(id: i32) -> Self {
        Self::message(id)
    }
}

#[cfg(test)]
mod tests;
