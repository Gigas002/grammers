// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::time::Duration;

use super::SendOptions;

/// How messages are forwarded.
///
/// # Examples
///
/// ```
/// use grammers_client::message::{ForwardOptions, SendOptions};
///
/// // Copies of the messages in a topic, without notifying people.
/// let options = ForwardOptions::new()
///     .hide_sender(true)
///     .options(SendOptions::new().topic(5).silent(true));
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForwardOptions {
    pub(crate) hide_sender: bool,
    pub(crate) hide_captions: bool,
    pub(crate) with_my_score: bool,
    pub(crate) video_timestamp: Option<i32>,
    pub(crate) options: SendOptions,
}

impl ForwardOptions {
    /// The options that messages are forwarded with by default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to send copies that don't say who sent the original messages.
    pub fn hide_sender(mut self, hide_sender: bool) -> Self {
        self.hide_sender = hide_sender;
        self
    }

    /// Whether to remove the captions of media, which also hides the sender.
    pub fn hide_captions(mut self, hide_captions: bool) -> Self {
        self.hide_captions = hide_captions;
        self
    }

    /// Whether to include your score, when forwarding a game.
    pub fn with_my_score(mut self, with_my_score: bool) -> Self {
        self.with_my_score = with_my_score;
        self
    }

    /// Where the video starts to play, when forwarding one.
    pub fn video_timestamp(mut self, timestamp: Duration) -> Self {
        self.video_timestamp = Some(timestamp.as_secs().try_into().unwrap_or(i32::MAX));
        self
    }

    /// The options that are common to all messages.
    ///
    /// Forwarded messages can't reply to others, clear the draft or change the order of sticker sets,
    /// so those aren't used.
    pub fn options(mut self, options: SendOptions) -> Self {
        self.options = options;
        self
    }
}
