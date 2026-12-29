// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use crate::Client;
use crate::client::HistoryIter;
use crate::client::messages::{HistoryRequest, Page};

#[cfg(test)]
mod tests;

/// Iterator returned by [`Client::iter_thread`].
pub type ThreadIter = HistoryIter<tl::functions::messages::GetReplies>;

impl HistoryRequest for tl::functions::messages::GetReplies {
    fn page(&mut self) -> Page<'_> {
        Page {
            peer: &self.peer,
            offset_id: &mut self.offset_id,
            offset_date: &mut self.offset_date,
            add_offset: &mut self.add_offset,
            limit: &mut self.limit,
            min_id: &mut self.min_id,
        }
    }
}

impl Client {
    /// Iterates over the messages of a thread, from the newest to the oldest unless it's reversed.
    ///
    /// The thread is a topic of a forum, the replies to a message of a group, or the comments of a
    /// post in a channel. The comments are messages of another chat, the group that is linked to the
    /// channel, so they have to be replied to there.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(forum: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// let topic_id = 5;
    /// let mut messages = client.iter_thread(forum, topic_id).limit(100);
    /// while let Some(message) = messages.next().await? {
    ///     println!("{}", message.text());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn iter_thread<C: Into<PeerRef>>(&self, peer: C, thread_id: i32) -> ThreadIter {
        ThreadIter::from_request(
            self,
            tl::functions::messages::GetReplies {
                peer: peer.into().into(),
                msg_id: thread_id,
                offset_id: 0,
                offset_date: 0,
                add_offset: 0,
                limit: 0,
                max_id: 0,
                min_id: 0,
                hash: 0,
            },
        )
    }
}
