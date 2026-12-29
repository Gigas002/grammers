// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in sticker set, recent sticker, saved GIF, and sticker sending wrappers.

#![cfg(feature = "stickers")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;
use crate::message::{InputMessage, Message};

/// Summary metadata for a Telegram sticker set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickerSetSummary {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    pub short_name: String,
    pub count: i32,
    pub archived: bool,
    pub official: bool,
    pub masks: bool,
    pub emojis: bool,
    pub thumb_dc_id: Option<i32>,
    pub thumb_document_id: Option<i64>,
}

impl From<tl::enums::StickerSet> for StickerSetSummary {
    fn from(raw: tl::enums::StickerSet) -> Self {
        match raw {
            tl::enums::StickerSet::Set(s) => Self {
                id: s.id,
                access_hash: s.access_hash,
                title: s.title,
                short_name: s.short_name,
                count: s.count,
                archived: s.archived,
                official: s.official,
                masks: s.masks,
                emojis: s.emojis,
                thumb_dc_id: s.thumb_dc_id,
                thumb_document_id: s.thumb_document_id,
            },
        }
    }
}

/// A sticker or saved GIF document with extracted display metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct StickerItem {
    pub id: i64,
    pub access_hash: i64,
    pub file_reference: Vec<u8>,
    pub dc_id: i32,
    pub mime_type: String,
    pub size: i64,
    pub emoji: Option<String>,
    pub width: i32,
    pub height: i32,
    pub is_animated: bool,
    pub is_video: bool,
    pub raw: tl::types::Document,
}

impl StickerItem {
    /// Extract a [`StickerItem`] from a raw [`tl::enums::Document`], returning `None` for `Empty`.
    pub fn from_raw(raw: tl::enums::Document) -> Option<Self> {
        let doc = match raw {
            tl::enums::Document::Document(d) => d,
            tl::enums::Document::Empty(_) => return None,
        };

        let mut emoji = None;
        let mut width = 0;
        let mut height = 0;
        let mut is_animated = doc.mime_type == "application/x-tgsticker";
        let mut is_video = doc.mime_type == "video/webm" || doc.mime_type == "video/mp4";

        for attr in &doc.attributes {
            match attr {
                tl::enums::DocumentAttribute::Sticker(s) => {
                    if !s.alt.is_empty() {
                        emoji = Some(s.alt.clone());
                    }
                }
                tl::enums::DocumentAttribute::ImageSize(sz) => {
                    width = sz.w;
                    height = sz.h;
                }
                tl::enums::DocumentAttribute::Video(v) => {
                    width = v.w;
                    height = v.h;
                    is_video = true;
                }
                tl::enums::DocumentAttribute::Animated => {
                    is_animated = true;
                }
                _ => {}
            }
        }

        Some(Self {
            id: doc.id,
            access_hash: doc.access_hash,
            file_reference: doc.file_reference.clone(),
            dc_id: doc.dc_id,
            mime_type: doc.mime_type.clone(),
            size: doc.size,
            emoji,
            width,
            height,
            is_animated,
            is_video,
            raw: doc,
        })
    }

    /// Build a raw [`tl::enums::InputDocument`] suitable for sending this sticker or GIF.
    pub fn to_input_document(&self) -> tl::enums::InputDocument {
        tl::types::InputDocument {
            id: self.id,
            access_hash: self.access_hash,
            file_reference: self.file_reference.clone(),
        }
        .into()
    }
}

/// Full contents of a sticker set returned by [`Client::sticker_set`].
#[derive(Clone, Debug, PartialEq)]
pub struct StickerSetContents {
    pub set: StickerSetSummary,
    pub stickers: Vec<StickerItem>,
}

/// Selector for fetching a sticker set via [`Client::sticker_set`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StickerSetSelector {
    Id { id: i64, access_hash: i64 },
    ShortName(String),
    EmojiGenericAnimations,
    AnimatedEmoji,
    Dice(String),
}

impl From<StickerSetSelector> for tl::enums::InputStickerSet {
    fn from(selector: StickerSetSelector) -> Self {
        match selector {
            StickerSetSelector::Id { id, access_hash } => {
                tl::types::InputStickerSetId { id, access_hash }.into()
            }
            StickerSetSelector::ShortName(short_name) => {
                tl::types::InputStickerSetShortName { short_name }.into()
            }
            StickerSetSelector::EmojiGenericAnimations => {
                tl::enums::InputStickerSet::EmojiGenericAnimations
            }
            StickerSetSelector::AnimatedEmoji => tl::enums::InputStickerSet::AnimatedEmoji,
            StickerSetSelector::Dice(emoticon) => {
                tl::types::InputStickerSetDice { emoticon }.into()
            }
        }
    }
}

impl Client {
    /// Fetch all installed sticker sets (`messages.getAllStickers`).
    pub async fn installed_sticker_sets(&self) -> Result<Vec<StickerSetSummary>, InvocationError> {
        match self
            .invoke(&tl::functions::messages::GetAllStickers { hash: 0 })
            .await?
        {
            tl::enums::messages::AllStickers::Stickers(all) => {
                Ok(all.sets.into_iter().map(Into::into).collect())
            }
            tl::enums::messages::AllStickers::NotModified => Ok(Vec::new()),
        }
    }

    /// Fetch recently used stickers (`messages.getRecentStickers`).
    pub async fn recent_stickers(
        &self,
        attached: bool,
    ) -> Result<Vec<StickerItem>, InvocationError> {
        match self
            .invoke(&tl::functions::messages::GetRecentStickers { attached, hash: 0 })
            .await?
        {
            tl::enums::messages::RecentStickers::Stickers(recent) => Ok(recent
                .stickers
                .into_iter()
                .filter_map(StickerItem::from_raw)
                .collect()),
            tl::enums::messages::RecentStickers::NotModified => Ok(Vec::new()),
        }
    }

    /// Fetch the documents inside a sticker set (`messages.getStickerSet`).
    pub async fn sticker_set(
        &self,
        selector: StickerSetSelector,
    ) -> Result<Option<StickerSetContents>, InvocationError> {
        match self
            .invoke(&tl::functions::messages::GetStickerSet {
                stickerset: selector.into(),
                hash: 0,
            })
            .await?
        {
            tl::enums::messages::StickerSet::Set(full) => Ok(Some(StickerSetContents {
                set: full.set.into(),
                stickers: full
                    .documents
                    .into_iter()
                    .filter_map(StickerItem::from_raw)
                    .collect(),
            })),
            tl::enums::messages::StickerSet::NotModified => Ok(None),
        }
    }

    /// Send an existing sticker or GIF document to `peer` using `InputMediaDocument`.
    pub async fn send_sticker<C: Into<PeerRef>>(
        &self,
        peer: C,
        sticker: &StickerItem,
        reply_to: Option<i32>,
        silent: bool,
    ) -> Result<Message, InvocationError> {
        let media = tl::types::InputMediaDocument {
            spoiler: false,
            id: sticker.to_input_document(),
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
            query: None,
        };
        let input = InputMessage::new()
            .reply_to(reply_to)
            .silent(silent)
            .media(media);
        self.send_message(peer, input).await
    }

    /// Fetch the user's saved GIFs (`messages.getSavedGifs`).
    pub async fn saved_gifs(&self) -> Result<Vec<StickerItem>, InvocationError> {
        match self
            .invoke(&tl::functions::messages::GetSavedGifs { hash: 0 })
            .await?
        {
            tl::enums::messages::SavedGifs::Gifs(saved) => Ok(saved
                .gifs
                .into_iter()
                .filter_map(StickerItem::from_raw)
                .collect()),
            tl::enums::messages::SavedGifs::NotModified => Ok(Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests;
