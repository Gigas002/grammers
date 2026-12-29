// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in forum topics CRUD and pagination (`messages.getForumTopics`, `createForumTopic`, etc.), and
//! the messages in them.

#![cfg(feature = "topics")]

use std::collections::HashMap;

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;

mod thread;

use crate::utils::generate_random_id;
pub use thread::ThreadIter;

/// Decoded metadata for a single forum topic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForumTopicInfo {
    pub id: i32,
    pub date: i32,
    pub title: String,
    pub icon_color: i32,
    pub icon_emoji_id: Option<i64>,
    pub top_message: i32,
    pub read_inbox_max_id: i32,
    pub read_outbox_max_id: i32,
    pub unread_count: i32,
    pub unread_mentions_count: i32,
    pub unread_reactions_count: i32,
    pub closed: bool,
    pub pinned: bool,
    pub hidden: bool,
    pub is_mine: bool,
    pub short: bool,
    pub draft_text: Option<String>,
    pub last_message_text: Option<String>,
    pub last_message_date: Option<i32>,
}

/// Paginated response returned by [`Client::forum_topics`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForumTopicsPage {
    pub count: i32,
    pub topics: Vec<ForumTopicInfo>,
    pub next_offset_date: i32,
    pub next_offset_id: i32,
    pub next_offset_topic: i32,
}

/// Decode a raw `messages.ForumTopics` payload into a [`ForumTopicsPage`] with last-message
/// snippet lookup and next-page pagination cursors.
pub(crate) fn decode_forum_topics_page(raw: tl::types::messages::ForumTopics) -> ForumTopicsPage {
    let mut msg_lookup: HashMap<i32, (String, i32)> = HashMap::with_capacity(raw.messages.len());
    for msg in raw.messages {
        match msg {
            tl::enums::Message::Message(m) => {
                msg_lookup.insert(m.id, (m.message, m.date));
            }
            tl::enums::Message::Service(s) => {
                msg_lookup.insert(s.id, (String::new(), s.date));
            }
            tl::enums::Message::Empty(_) => {}
        }
    }

    let mut topics = Vec::with_capacity(raw.topics.len());
    for topic in raw.topics {
        if let tl::enums::ForumTopic::Topic(t) = topic {
            let draft_text = match t.draft {
                Some(tl::enums::DraftMessage::Message(d)) if !d.message.is_empty() => {
                    Some(d.message)
                }
                _ => None,
            };
            let (last_message_text, last_message_date) = match msg_lookup.get(&t.top_message) {
                Some((text, date)) => ((!text.is_empty()).then(|| text.clone()), Some(*date)),
                None => (None, None),
            };
            topics.push(ForumTopicInfo {
                id: t.id,
                date: t.date,
                title: t.title,
                icon_color: t.icon_color,
                icon_emoji_id: t.icon_emoji_id,
                top_message: t.top_message,
                read_inbox_max_id: t.read_inbox_max_id,
                read_outbox_max_id: t.read_outbox_max_id,
                unread_count: t.unread_count,
                unread_mentions_count: t.unread_mentions_count,
                unread_reactions_count: t.unread_reactions_count,
                closed: t.closed,
                pinned: t.pinned,
                hidden: t.hidden,
                is_mine: t.my,
                short: t.short,
                draft_text,
                last_message_text,
                last_message_date,
            });
        }
    }

    let (next_offset_date, next_offset_id, next_offset_topic) = topics
        .last()
        .map(|last| {
            (
                last.last_message_date.unwrap_or(last.date),
                last.top_message,
                last.id,
            )
        })
        .unwrap_or((0, 0, 0));

    ForumTopicsPage {
        count: raw.count,
        topics,
        next_offset_date,
        next_offset_id,
        next_offset_topic,
    }
}

impl Client {
    /// Fetch a page of forum topics for a forum peer (`messages.getForumTopics`).
    pub async fn forum_topics<C: Into<PeerRef>>(
        &self,
        peer: C,
        query: Option<String>,
        offset_date: i32,
        offset_id: i32,
        offset_topic: i32,
        limit: i32,
    ) -> Result<ForumTopicsPage, InvocationError> {
        let tl::enums::messages::ForumTopics::Topics(raw) = self
            .invoke(&tl::functions::messages::GetForumTopics {
                peer: peer.into().into(),
                q: query,
                icon_emoji_id: None,
                closed: None,
                offset_date,
                offset_id,
                offset_topic,
                limit: limit.clamp(1, 100),
            })
            .await?;

        let _ = self
            .build_peer_map(raw.users.clone(), raw.chats.clone())
            .await;
        Ok(decode_forum_topics_page(raw))
    }

    /// Create a new forum topic (`messages.createForumTopic`).
    pub async fn create_forum_topic<C: Into<PeerRef>>(
        &self,
        peer: C,
        title: &str,
        icon_color: Option<i32>,
        icon_emoji_id: Option<i64>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::CreateForumTopic {
            title_missing: false,
            peer: peer.into().into(),
            title: title.to_string(),
            icon_color,
            icon_emoji_id,
            random_id: generate_random_id(),
            send_as: None,
        })
        .await
        .map(drop)
    }

    /// Edit an existing forum topic (`messages.editForumTopic`).
    pub async fn edit_forum_topic<C: Into<PeerRef>>(
        &self,
        peer: C,
        topic_id: i32,
        title: Option<String>,
        icon_emoji_id: Option<i64>,
        closed: Option<bool>,
        hidden: Option<bool>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::EditForumTopic {
            peer: peer.into().into(),
            topic_id,
            title,
            icon_emoji_id,
            closed,
            hidden,
        })
        .await
        .map(drop)
    }

    /// Pin or unpin a forum topic (`messages.updatePinnedForumTopic`).
    pub async fn pin_forum_topic<C: Into<PeerRef>>(
        &self,
        peer: C,
        topic_id: i32,
        pinned: bool,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::UpdatePinnedForumTopic {
            peer: peer.into().into(),
            topic_id,
            pinned,
        })
        .await
        .map(drop)
    }

    /// Delete all message history inside a forum topic (`messages.deleteTopicHistory`).
    pub async fn delete_topic_history<C: Into<PeerRef>>(
        &self,
        peer: C,
        top_msg_id: i32,
    ) -> Result<(), InvocationError> {
        self.invoke_for_all_messages(&tl::functions::messages::DeleteTopicHistory {
            peer: peer.into().into(),
            top_msg_id,
        })
        .await
    }
}

#[cfg(test)]
mod tests;
