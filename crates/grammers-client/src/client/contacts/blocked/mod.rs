// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;
use tracing::warn;

use crate::Client;
use crate::client::IterBuffer;
use crate::peer::Peer;

#[cfg(test)]
mod tests;

const MAX_LIMIT: usize = 100;

/// What someone is blocked from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockList {
    /// Writing to you, calling you, and seeing when you were online. It includes your stories.
    #[default]
    Main,
    /// Only seeing your stories.
    Stories,
}

/// Someone that you blocked.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BlockedPeer {
    /// Usually a user, but channels that write in groups can be blocked too.
    pub peer: Peer,
    /// When it was blocked, as a Unix timestamp.
    pub date: i32,
}

/// What else to do when blocking who replied to you, for [`Client::block_from_replies`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockFromReplies {
    pub(crate) delete_message: bool,
    pub(crate) delete_all: bool,
    pub(crate) report_spam: bool,
}

impl BlockFromReplies {
    /// Only block them.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to delete the reply.
    pub fn delete_message(mut self, delete: bool) -> Self {
        self.delete_message = delete;
        self
    }

    /// Whether to delete all the replies of the same sender.
    pub fn delete_all(mut self, delete: bool) -> Self {
        self.delete_all = delete;
        self
    }

    /// Whether to report the sender for spam.
    pub fn report_spam(mut self, report: bool) -> Self {
        self.report_spam = report;
        self
    }
}

/// Iterator returned by [`Client::iter_blocked`].
pub type BlockedIter = IterBuffer<tl::functions::contacts::GetBlocked, BlockedPeer>;

impl BlockedIter {
    fn new(client: &Client, list: BlockList) -> Self {
        Self::from_request(
            client,
            MAX_LIMIT,
            tl::functions::contacts::GetBlocked {
                my_stories_from: list == BlockList::Stories,
                offset: 0,
                limit: 0,
            },
        )
    }

    /// How many are blocked.
    ///
    /// This only performs a network call if [`Self::next`] has not been called before.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn total(&mut self) -> Result<usize, InvocationError> {
        if self.total.is_none() {
            self.fill_buffer().await?;
        }
        Ok(self.total.unwrap_or(0))
    }

    /// The next one, or `None` if there are no more or the limit is reached.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn next(&mut self) -> Result<Option<BlockedPeer>, InvocationError> {
        loop {
            if let Some(result) = self.next_raw() {
                return result;
            }
            self.fill_buffer().await?;
        }
    }

    async fn fill_buffer(&mut self) -> Result<(), InvocationError> {
        self.request.limit = self.determine_limit(MAX_LIMIT);
        let (total, blocked, users, chats) = match self.client.invoke(&self.request).await? {
            tl::enums::contacts::Blocked::Blocked(all) => {
                self.last_chunk = true;
                (all.blocked.len(), all.blocked, all.users, all.chats)
            }
            tl::enums::contacts::Blocked::Slice(some) => {
                self.last_chunk = some.blocked.is_empty();
                let total = some.count.max(0) as usize;
                (total, some.blocked, some.users, some.chats)
            }
        };
        self.request.offset += blocked.len() as i32;
        self.total = Some(total);

        let peers = self.client.build_peer_map(users, chats).await;
        self.buffer
            .extend(blocked.into_iter().filter_map(|blocked| {
                let tl::enums::PeerBlocked::Blocked(blocked) = blocked;
                let id = PeerId::from(blocked.peer_id);
                let Some(peer) = peers.get(id).cloned() else {
                    warn!(?id, "skipping blocked peer without information");
                    return None;
                };
                Some(BlockedPeer {
                    peer,
                    date: blocked.date,
                })
            }));
        Ok(())
    }
}

impl Client {
    /// Blocks a user or a channel.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn block<P: Into<PeerRef>>(
        &self,
        peer: P,
        list: BlockList,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::contacts::Block {
            my_stories_from: list == BlockList::Stories,
            id: peer.into().into(),
        })
        .await
        .map(drop)
    }

    /// Unblocks a user or a channel, in the same list where it was blocked.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn unblock<P: Into<PeerRef>>(
        &self,
        peer: P,
        list: BlockList,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::contacts::Unblock {
            my_stories_from: list == BlockList::Stories,
            id: peer.into().into(),
        })
        .await
        .map(drop)
    }

    /// Iterates over those who are blocked, starting with the last one.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::client::BlockList;
    ///
    /// let mut blocked = client.iter_blocked(BlockList::Main);
    /// while let Some(blocked) = blocked.next().await? {
    ///     println!("{:?}", blocked.peer.name());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn iter_blocked(&self, list: BlockList) -> BlockedIter {
        BlockedIter::new(self, list)
    }

    /// Blocks who sent a message that you see in the chat *Replies*, where you may not know who it
    /// is.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn block_from_replies(
        &self,
        message_id: i32,
        options: BlockFromReplies,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::contacts::BlockFromReplies {
            delete_message: options.delete_message,
            delete_history: options.delete_all,
            report_spam: options.report_spam,
            msg_id: message_id,
        })
        .await
        .map(drop)
    }
}
