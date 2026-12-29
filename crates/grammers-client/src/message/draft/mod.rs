// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types as tl;
use jiff::Timestamp;

use super::{InputMessage, ReplyTo};
use crate::utils;

#[cfg(test)]
mod tests;

/// A message that was written, but not sent yet.
///
/// Telegram keeps one for each chat or topic, and shows it in all the devices of the account.
///
/// # Examples
///
/// ```
/// # async fn f(dialog: grammers_client::peer::Dialog, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
/// if let Some(draft) = dialog.draft() {
///     // Send it, as it was written.
///     let message = draft.to_input().clear_draft(true);
///     client.send_message(dialog.peer_ref(), message).await?;
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub raw: tl::types::DraftMessage,
}

impl Draft {
    /// Returns `None` if the draft was removed.
    pub fn from_raw(raw: tl::enums::DraftMessage) -> Option<Self> {
        match raw {
            tl::enums::DraftMessage::Empty(_) => None,
            tl::enums::DraftMessage::Message(raw) => Some(Self { raw }),
        }
    }

    /// The text without its formatting. It's empty if there's only a reply.
    pub fn text(&self) -> &str {
        &self.raw.message
    }

    /// When it was saved.
    pub fn date(&self) -> Timestamp {
        utils::date(self.raw.date)
    }

    /// The message that it replies to.
    pub fn reply_to(&self) -> Option<ReplyTo> {
        self.raw.reply_to.as_ref().and_then(ReplyTo::from_raw)
    }

    /// The topic where it is, unless it's only in the chat.
    pub fn topic(&self) -> Option<i32> {
        match self.raw.reply_to.as_ref()? {
            tl::enums::InputReplyTo::Message(message) => message.top_msg_id,
            _ => None,
        }
    }

    /// The same message, to send it or to save it after changing something.
    ///
    /// Only a post that is suggested to a channel loses its price and date.
    pub fn to_input(&self) -> InputMessage {
        let raw = self.raw.clone();
        let mut message = InputMessage::new()
            .text(raw.message)
            .fmt_entities(raw.entities.unwrap_or_default())
            .link_preview(!raw.no_webpage)
            .invert_media(raw.invert_media);
        message.media = raw.media;
        message.rich_message = raw.rich_message.map(to_input_rich_message);
        message.options.reply_to = self.reply_to();
        message.options.topic = self.topic();
        message.options.effect = raw.effect;
        message
    }
}

fn to_input_rich_message(message: tl::enums::RichMessage) -> tl::enums::InputRichMessage {
    let tl::enums::RichMessage::Message(message) = message;
    let photos = message.photos.into_iter().filter_map(|photo| match photo {
        tl::enums::Photo::Empty(_) => None,
        tl::enums::Photo::Photo(photo) => Some(
            tl::types::InputPhoto {
                id: photo.id,
                access_hash: photo.access_hash,
                file_reference: photo.file_reference,
            }
            .into(),
        ),
    });
    let documents = message.documents.into_iter().filter_map(|file| match file {
        tl::enums::Document::Empty(_) => None,
        tl::enums::Document::Document(document) => Some(
            tl::types::InputDocument {
                id: document.id,
                access_hash: document.access_hash,
                file_reference: document.file_reference,
            }
            .into(),
        ),
    });
    tl::types::InputRichMessage {
        rtl: message.rtl,
        // The links that there are were already found.
        noautolink: true,
        blocks: message.blocks,
        photos: Some(photos.collect()),
        documents: Some(documents.collect()),
        users: None,
    }
    .into()
}
