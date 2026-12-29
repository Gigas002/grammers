// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Deleting the messages of a chat, and saying which ones were seen.

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use super::Client;

#[cfg(test)]
mod tests;

/// How many messages a request can have.
const MAX_MESSAGES: usize = 100;

/// How often a message was seen and shared, from [`Client::view_messages`].
#[derive(Clone, Debug, PartialEq)]
pub struct MessageViews {
    pub message_id: i32,
    /// Only messages of channels have it, also when they are forwarded.
    pub views: Option<i32>,
    pub forwards: Option<i32>,
    /// The replies, or the comments of a post.
    pub replies: Option<tl::types::MessageReplies>,
}

impl Client {
    /// Deletes all messages of a chat, and removes it from your list of chats.
    ///
    /// Everyone else keeps them, unless it's `for_everyone`. That's possible in private chats, and in
    /// the groups and channels that you own.
    ///
    /// You are still a member of groups and channels, and they stay in the list if they are large:
    /// use [`Self::delete_dialog`] to leave them.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because you can't delete them for everyone.
    pub async fn delete_history<C: Into<PeerRef>>(
        &self,
        chat: C,
        for_everyone: bool,
    ) -> Result<(), InvocationError> {
        self.delete_all_messages(chat.into(), for_everyone, false)
            .await
    }

    /// Deletes all messages of a chat, which stays in your list of chats.
    ///
    /// Otherwise it's like [`Self::delete_history`].
    ///
    /// # Errors
    ///
    /// If the request fails, for example because you can't delete them for everyone.
    pub async fn clear_history<C: Into<PeerRef>>(
        &self,
        chat: C,
        for_everyone: bool,
    ) -> Result<(), InvocationError> {
        self.delete_all_messages(chat.into(), for_everyone, true)
            .await
    }

    async fn delete_all_messages(
        &self,
        chat: PeerRef,
        for_everyone: bool,
        just_clear: bool,
    ) -> Result<(), InvocationError> {
        if chat.id.kind() != PeerKind::Channel {
            return self
                .invoke_for_all_messages(&tl::functions::messages::DeleteHistory {
                    just_clear,
                    revoke: for_everyone,
                    peer: chat.into(),
                    max_id: 0,
                    min_date: None,
                    max_date: None,
                })
                .await;
        }
        // Channels need the last message, unlike other chats.
        let Some(last) = self.iter_messages(chat).limit(1).next().await? else {
            return Ok(());
        };
        self.invoke(&tl::functions::channels::DeleteHistory {
            for_everyone,
            channel: chat.into(),
            max_id: last.id(),
        })
        .await
        .map(drop)
    }

    /// Marks the messages of a topic, a thread or the comments of a post as read, up to one of them.
    ///
    /// The `thread` is the identifier of the topic, or of the message that started the thread.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn mark_thread_as_read<C: Into<PeerRef>>(
        &self,
        chat: C,
        thread: i32,
        message_id: i32,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::ReadDiscussion {
            peer: chat.into().into(),
            msg_id: thread,
            read_max_id: message_id,
        })
        .await
        .map(drop)
    }

    /// Marks what is in some messages as seen: voice and video messages as played, and mentions and
    /// reactions as read.
    ///
    /// # Errors
    ///
    /// If a request fails.
    pub async fn mark_contents_as_read<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_ids: &[i32],
    ) -> Result<(), InvocationError> {
        let chat = chat.into();
        for ids in message_ids.chunks(MAX_MESSAGES) {
            let id = ids.to_vec();
            if chat.id.kind() == PeerKind::Channel {
                let channel = chat.into();
                self.invoke(&tl::functions::channels::ReadMessageContents { channel, id })
                    .await?;
            } else {
                self.invoke(&tl::functions::messages::ReadMessageContents { id })
                    .await?;
            }
        }
        Ok(())
    }

    /// Counts that you saw some messages of a chat, and returns how many people did.
    ///
    /// This doesn't mark them as read: use [`Self::mark_as_read_until`] too.
    ///
    /// # Errors
    ///
    /// If a request fails.
    pub async fn view_messages<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_ids: &[i32],
    ) -> Result<Vec<MessageViews>, InvocationError> {
        self.get_views(chat.into(), message_ids, true).await
    }

    /// Fetches how many people saw some messages of a chat, without counting you.
    ///
    /// # Errors
    ///
    /// If a request fails.
    pub async fn message_views<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_ids: &[i32],
    ) -> Result<Vec<MessageViews>, InvocationError> {
        self.get_views(chat.into(), message_ids, false).await
    }

    async fn get_views(
        &self,
        chat: PeerRef,
        message_ids: &[i32],
        increment: bool,
    ) -> Result<Vec<MessageViews>, InvocationError> {
        let mut all = Vec::with_capacity(message_ids.len());
        for ids in message_ids.chunks(MAX_MESSAGES) {
            let tl::enums::messages::MessageViews::Views(found) = self
                .invoke(&tl::functions::messages::GetMessagesViews {
                    peer: chat.into(),
                    id: ids.to_vec(),
                    increment,
                })
                .await?;
            // They have no identifier, but they are in the same order.
            if found.views.len() != ids.len() {
                return Err(InvocationError::Dropped(
                    "the response does not have the views of each message",
                ));
            }
            // Who replied lately.
            let _ = self.build_peer_map(found.users, found.chats).await;
            all.extend(ids.iter().zip(found.views).map(
                |(&message_id, tl::enums::MessageViews::Views(found))| {
                    MessageViews {
                        message_id,
                        views: found.views,
                        forwards: found.forwards,
                        replies: found
                            .replies
                            .map(|tl::enums::MessageReplies::Replies(replies)| replies),
                    }
                },
            ));
        }
        Ok(all)
    }
}
