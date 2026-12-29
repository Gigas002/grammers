// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in inline bot result classification and send options.

#![cfg(feature = "inline-bots")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::bots::InlineResult;
use crate::message::SendOptions;
use crate::utils::generate_random_id;

/// Classification of a Telegram inline bot result across all 12 standard kinds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineResultKind {
    Article,
    Photo,
    Gif,
    Mpeg4Gif,
    Video,
    Audio,
    Voice,
    Document,
    Location,
    Venue,
    Contact,
    Sticker,
    Game,
    Other(String),
}

/// Options for sending an inline bot result via [`InlineResult::send_with_options`].
///
/// # Examples
///
/// ```
/// use grammers_client::client::InlineSendOptions;
/// use grammers_client::message::SendOptions;
///
/// let options = InlineSendOptions::new()
///     .hide_via(true)
///     .options(SendOptions::new().silent(true).reply(123));
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineSendOptions {
    hide_via: bool,
    options: SendOptions,
}

impl InlineSendOptions {
    /// The options that results have by default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether to not show that the message comes from the bot.
    ///
    /// This only works with the bots for GIFs, images and places in the configuration of Telegram.
    pub fn hide_via(mut self, hide_via: bool) -> Self {
        self.hide_via = hide_via;
        self
    }

    /// The options that are common to all messages.
    ///
    /// Results can't be protected, repeated, sent with an effect, sent faster by paying, or change the
    /// order of sticker sets, so those aren't used.
    pub fn options(mut self, options: SendOptions) -> Self {
        self.options = options;
        self
    }
}

/// Classify a Telegram inline bot result from its `type` string and optional media document.
pub fn classify_inline_result(
    type_str: &str,
    has_photo: bool,
    document: Option<&tl::types::Document>,
) -> InlineResultKind {
    match type_str {
        "article" => InlineResultKind::Article,
        "photo" => InlineResultKind::Photo,
        "gif" => InlineResultKind::Gif,
        "mpeg4_gif" => InlineResultKind::Mpeg4Gif,
        "video" => InlineResultKind::Video,
        "audio" => InlineResultKind::Audio,
        "voice" => InlineResultKind::Voice,
        "file" | "document" => InlineResultKind::Document,
        "geo" | "location" => InlineResultKind::Location,
        "venue" => InlineResultKind::Venue,
        "contact" => InlineResultKind::Contact,
        "sticker" => InlineResultKind::Sticker,
        "game" => InlineResultKind::Game,
        other => {
            if let Some(doc) = document {
                for attr in &doc.attributes {
                    match attr {
                        tl::enums::DocumentAttribute::Sticker(_) => {
                            return InlineResultKind::Sticker;
                        }
                        tl::enums::DocumentAttribute::Animated => {
                            return InlineResultKind::Gif;
                        }
                        tl::enums::DocumentAttribute::Audio(a) => {
                            return if a.voice {
                                InlineResultKind::Voice
                            } else {
                                InlineResultKind::Audio
                            };
                        }
                        tl::enums::DocumentAttribute::Video(_) => {
                            return InlineResultKind::Video;
                        }
                        _ => {}
                    }
                }
                return InlineResultKind::Document;
            }
            if has_photo {
                InlineResultKind::Photo
            } else {
                InlineResultKind::Other(other.to_string())
            }
        }
    }
}

impl InlineResult {
    /// Classify this inline result into a typed [`InlineResultKind`].
    pub fn kind(&self) -> InlineResultKind {
        match &self.raw {
            tl::enums::BotInlineResult::Result(r) => classify_inline_result(&r.r#type, false, None),
            tl::enums::BotInlineResult::BotInlineMediaResult(r) => {
                let doc = match r.document.as_ref() {
                    Some(tl::enums::Document::Document(d)) => Some(d),
                    _ => None,
                };
                classify_inline_result(&r.r#type, r.photo.is_some(), doc)
            }
        }
    }

    /// The description for this inline result, if any.
    pub fn description(&self) -> Option<&str> {
        match &self.raw {
            tl::enums::BotInlineResult::Result(r) => r.description.as_deref(),
            tl::enums::BotInlineResult::BotInlineMediaResult(r) => r.description.as_deref(),
        }
    }

    /// The URL associated with this inline result, if any.
    pub fn url(&self) -> Option<&str> {
        match &self.raw {
            tl::enums::BotInlineResult::Result(r) => r.url.as_deref(),
            tl::enums::BotInlineResult::BotInlineMediaResult(_) => None,
        }
    }

    /// Send this inline result to `peer` with explicit [`InlineSendOptions`].
    pub async fn send_with_options<C: Into<PeerRef>>(
        &self,
        peer: C,
        options: InlineSendOptions,
    ) -> Result<(), InvocationError> {
        let peer = peer.into();
        let InlineSendOptions { hide_via, options } = options;
        self.client
            .invoke(&tl::functions::messages::SendInlineBotResult {
                silent: options.silent,
                background: options.background,
                clear_draft: options.clear_draft,
                hide_via,
                peer: peer.into(),
                reply_to: self.client.raw_reply_to(peer, &options).await?,
                random_id: generate_random_id(),
                query_id: self.query_id,
                id: self.id().to_string(),
                schedule_date: options.schedule_date,
                send_as: options.send_as.map(Into::into),
                quick_reply_shortcut: None,
                allow_paid_stars: options.paid_stars,
            })
            .await
            .map(drop)
    }
}

#[cfg(test)]
mod tests;
