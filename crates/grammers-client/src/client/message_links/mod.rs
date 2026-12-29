// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in links to messages.

#![cfg(feature = "message-links")]

use std::fmt::Write;
use std::time::Duration;

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use crate::utils::encode_base64url;

#[cfg(test)]
mod tests;

/// What a link to a message shows, for [`Client::message_link`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkOptions {
    single: bool,
    in_thread: bool,
    timestamp: Option<Duration>,
    task: Option<i32>,
    poll_option: Option<Vec<u8>>,
}

impl LinkOptions {
    /// The link shows the message in the chat, with the rest of its album.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to show only this message, and not the others of its album.
    pub fn single(mut self, single: bool) -> Self {
        self.single = single;
        self
    }

    /// Whether to show the message in its topic, in its thread, or as a comment of a post.
    pub fn in_thread(mut self, in_thread: bool) -> Self {
        self.in_thread = in_thread;
        self
    }

    /// Where the video or audio of the message starts to play, to the second.
    ///
    /// The link is only for that message, as if [`Self::single`] was used.
    pub fn timestamp(mut self, timestamp: Duration) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// Shows this task of a to-do list.
    pub fn task(mut self, id: i32) -> Self {
        self.task = Some(id);
        self
    }

    /// Shows this option of a poll.
    pub fn poll_option<T: Into<Vec<u8>>>(mut self, option: T) -> Self {
        self.poll_option = Some(option.into());
        self
    }

    fn seconds(&self) -> Option<u64> {
        let seconds = self.timestamp?.as_secs();
        (seconds != 0).then_some(seconds)
    }

    /// Adds what Telegram doesn't include in its links.
    fn complete(&self, mut link: String) -> String {
        let mut separator = if link.contains('?') { '&' } else { '?' };
        let mut add = |name: &str, value: &str| {
            write!(link, "{separator}{name}={value}").expect("writing to a string can't fail");
            separator = '&';
        };
        if let Some(seconds) = self.seconds() {
            add("t", &format_timestamp(seconds));
        }
        if let Some(task) = self.task {
            add("task", &task.to_string());
        }
        if let Some(option) = &self.poll_option {
            add("option", &encode_base64url(option));
        }
        link
    }
}

/// Such as `5`, `1m5s` or `1h1m5s`.
fn format_timestamp(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{rest}"),
        (0, _) => format!("{minutes}m{rest}s"),
        _ => format!("{hours}h{minutes}m{rest}s"),
    }
}

impl Client {
    /// Makes a link to a message of a supergroup or channel.
    ///
    /// Everyone can open it if the chat has a username, and otherwise only its members.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(channel: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use std::time::Duration;
    /// use grammers_client::client::LinkOptions;
    ///
    /// let options = LinkOptions::new().timestamp(Duration::from_secs(90));
    /// let link = client.message_link(channel, 123, options).await?;
    /// println!("Watch it from here: {link}"); // https://t.me/username/123?single&t=1m30s
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the chat is another kind, whose messages have no links, or if the request fails.
    pub async fn message_link<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_id: i32,
        options: LinkOptions,
    ) -> Result<String, InvocationError> {
        let grouped = !options.single && options.seconds().is_none();
        let exported = self
            .export_message_link(chat.into(), message_id, grouped, options.in_thread)
            .await?;
        Ok(options.complete(exported.link))
    }

    /// The HTML code to show a message in a website, which has to be from a chat with a username.
    ///
    /// It has the rest of its album, unless it has to be only a `single` message.
    ///
    /// # Errors
    ///
    /// If the messages of the chat can't be shown, or if the request fails.
    pub async fn message_embed_code<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_id: i32,
        single: bool,
    ) -> Result<String, InvocationError> {
        let exported = self
            .export_message_link(chat.into(), message_id, !single, false)
            .await?;
        if exported.html.is_empty() {
            return Err(InvocationError::Dropped(
                "only messages of public chats can be shown in websites",
            ));
        }
        Ok(exported.html)
    }

    async fn export_message_link(
        &self,
        chat: PeerRef,
        id: i32,
        grouped: bool,
        thread: bool,
    ) -> Result<tl::types::ExportedMessageLink, InvocationError> {
        if chat.id.kind() != PeerKind::Channel {
            return Err(InvocationError::Dropped(
                "only messages of supergroups and channels have links",
            ));
        }
        let tl::enums::ExportedMessageLink::Link(link) = self
            .invoke(&tl::functions::channels::ExportMessageLink {
                grouped,
                thread,
                channel: chat.into(),
                id,
            })
            .await?;
        Ok(link)
    }
}
