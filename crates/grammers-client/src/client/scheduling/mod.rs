// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in scheduled message listing, immediate send, and deletion.

#![cfg(feature = "scheduling")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;
use super::messages::unpack_messages;
use crate::message::Message;

/// Sentinel timestamp recognized by Telegram to send a message when the recipient comes online.
pub const SCHEDULE_WHEN_ONLINE: i32 = 0x7fff_fffe;

/// Delivery schedule for a scheduled message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleTime {
    /// Deliver at the given Unix timestamp (seconds).
    AtUnix(i32),
    /// Deliver once the recipient comes online (private chats only).
    WhenOnline,
}

impl ScheduleTime {
    /// Convert into the raw Telegram `schedule_date` integer.
    pub fn to_telegram_date(self) -> i32 {
        match self {
            Self::AtUnix(ts) => ts,
            Self::WhenOnline => SCHEDULE_WHEN_ONLINE,
        }
    }

    /// Decode a raw Telegram `schedule_date` integer.
    pub fn from_telegram_date(date: i32) -> Self {
        if date == SCHEDULE_WHEN_ONLINE {
            Self::WhenOnline
        } else {
            Self::AtUnix(date)
        }
    }
}

impl Client {
    /// Fetch all scheduled messages in `peer` (`messages.getScheduledHistory`).
    pub async fn scheduled_messages<C: Into<PeerRef>>(
        &self,
        peer: C,
    ) -> Result<Vec<Message>, InvocationError> {
        let peer = peer.into();
        let res = self
            .invoke(&tl::functions::messages::GetScheduledHistory {
                peer: peer.into(),
                hash: 0,
            })
            .await?;

        if matches!(res, tl::enums::messages::Messages::NotModified(_)) {
            return Ok(Vec::new());
        }

        let (messages, users, chats) = unpack_messages(res)?;
        let peers = self.build_peer_map(users, chats).await;
        Ok(messages
            .into_iter()
            .map(|m| Message::from_raw(self, m, Some(peer), peers.handle()))
            .collect())
    }

    /// Immediately send scheduled messages by ID (`messages.sendScheduledMessages`).
    pub async fn send_scheduled_now<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_ids: &[i32],
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::SendScheduledMessages {
            peer: peer.into().into(),
            id: message_ids.to_vec(),
        })
        .await
        .map(drop)
    }

    /// Delete scheduled messages by ID (`messages.deleteScheduledMessages`).
    pub async fn delete_scheduled_messages<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_ids: &[i32],
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::DeleteScheduledMessages {
            peer: peer.into().into(),
            id: message_ids.to_vec(),
        })
        .await
        .map(drop)
    }
}

#[cfg(test)]
mod tests;
