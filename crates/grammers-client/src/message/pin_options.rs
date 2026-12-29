// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

/// How a message is pinned.
///
/// # Examples
///
/// ```
/// use grammers_client::message::PinOptions;
///
/// let options = PinOptions::new().notify(true);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PinOptions {
    pub(crate) notify: bool,
    pub(crate) only_for_me: bool,
}

impl PinOptions {
    /// Messages are pinned for everyone, without notifying them, by default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to notify the members of the group. Private chats and channels never do it.
    pub fn notify(mut self, notify: bool) -> Self {
        self.notify = notify;
        self
    }

    /// Whether to pin the message only for yourself, which is only possible in private chats.
    pub fn only_for_me(mut self, only_for_me: bool) -> Self {
        self.only_for_me = only_for_me;
        self
    }
}
