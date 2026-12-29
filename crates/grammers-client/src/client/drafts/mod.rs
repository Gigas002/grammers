// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in drafts: messages that are kept in the account without being sent.

#![cfg(feature = "drafts")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use super::messages::parse_mention_entities;
use crate::message::{Draft, InputMessage};
use crate::peer::Peer;

#[cfg(test)]
mod tests;

/// A [`Draft`] and where it is.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ChatDraft {
    /// The chat where it was written.
    pub peer_id: PeerId,
    /// Information about the chat, if Telegram sent it.
    pub peer: Option<Peer>,
    /// The topic of the chat, if it was written in one.
    pub topic: Option<i32>,
    pub draft: Draft,
}

impl ChatDraft {
    /// The same message in the same topic, to send it or to save it after changing something.
    pub fn to_input(&self) -> InputMessage {
        let mut message = self.draft.to_input();
        message.options.topic = self.topic.or(message.options.topic);
        message
    }
}

impl Client {
    /// Saves a message without sending it, instead of the draft that was in the chat or in the topic
    /// of its options.
    ///
    /// It keeps the text, link preview, effect, and what it replies to except stories. An empty
    /// message removes the draft.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(peer: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::message::InputMessage;
    ///
    /// client.save_draft(peer, "To be continued").await?;
    /// client.save_draft(peer, InputMessage::new().text("In a topic").topic(5)).await?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the request fails, for example because you can't write in the chat.
    pub async fn save_draft<C: Into<PeerRef>, M: Into<InputMessage>>(
        &self,
        peer: C,
        draft: M,
    ) -> Result<(), InvocationError> {
        let draft = draft.into();
        self.invoke(&tl::functions::messages::SaveDraft {
            no_webpage: !draft.link_preview,
            invert_media: draft.invert_media,
            reply_to: draft.options.raw_draft_reply_to(),
            peer: peer.into().into(),
            message: draft.text,
            entities: parse_mention_entities(self, draft.entities).await,
            media: draft.media,
            effect: draft.options.effect,
            suggested_post: None,
            rich_message: draft.rich_message,
        })
        .await
        .map(drop)
    }

    /// Removes the draft of a chat, or of one of its topics.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn delete_draft<C: Into<PeerRef>>(
        &self,
        peer: C,
        topic: Option<i32>,
    ) -> Result<(), InvocationError> {
        let mut empty = InputMessage::new().link_preview(true);
        empty.options.topic = topic;
        self.save_draft(peer, empty).await
    }

    /// Fetches the drafts of all the chats and topics.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn drafts(&self) -> Result<Vec<ChatDraft>, InvocationError> {
        let (updates, users, chats) = match self
            .invoke(&tl::functions::messages::GetAllDrafts {})
            .await?
        {
            tl::enums::Updates::Updates(all) => (all.updates, all.users, all.chats),
            tl::enums::Updates::Combined(all) => (all.updates, all.users, all.chats),
            tl::enums::Updates::UpdateShort(one) => (vec![one.update], Vec::new(), Vec::new()),
            _ => {
                return Err(InvocationError::Dropped(
                    "the response does not have drafts",
                ));
            }
        };
        let peers = self.build_peer_map(users, chats).await;
        let drafts = updates.into_iter().filter_map(|update| {
            let tl::enums::Update::DraftMessage(update) = update else {
                return None;
            };
            let peer_id = PeerId::from(update.peer);
            Some(ChatDraft {
                peer_id,
                peer: peers.get(peer_id).cloned(),
                topic: update.top_msg_id,
                draft: Draft::from_raw(update.draft)?,
            })
        });
        Ok(drafts.collect())
    }

    /// Removes the drafts of all the chats and topics.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn clear_all_drafts(&self) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::ClearAllDrafts {})
            .await
            .map(drop)
    }
}
