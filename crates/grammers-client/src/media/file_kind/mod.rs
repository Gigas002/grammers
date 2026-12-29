// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! What files are for, as they are kept apart by [`FileCache`](crate::client::FileCache).

#![cfg(feature = "file-cache")]

use grammers_tl_types as tl;

use super::Document;

#[cfg(test)]
mod tests;

/// What a file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum FileKind {
    Photo,
    Video,
    /// A video without sound that is repeated, such as a GIF.
    Animation,
    VoiceNote,
    VideoNote,
    /// Music.
    Audio,
    /// Also custom emoji.
    Sticker,
    Document,
    /// A small version of a video or of another file.
    Thumbnail,
    ProfilePhoto,
}

impl FileKind {
    pub(crate) const ALL: [Self; 10] = [
        Self::Photo,
        Self::Video,
        Self::Animation,
        Self::VoiceNote,
        Self::VideoNote,
        Self::Audio,
        Self::Sticker,
        Self::Document,
        Self::Thumbnail,
        Self::ProfilePhoto,
    ];

    /// What can be known without more than where the file is.
    pub(crate) fn of_location(location: &tl::enums::InputFileLocation) -> Self {
        use tl::enums::InputFileLocation as Location;
        match location {
            Location::InputPhotoFileLocation(_) => Self::Photo,
            Location::InputPeerPhotoFileLocation(_) => Self::ProfilePhoto,
            Location::InputDocumentFileLocation(document) if !document.thumb_size.is_empty() => {
                Self::Thumbnail
            }
            Location::InputStickerSetThumb(_) => Self::Thumbnail,
            _ => Self::Document,
        }
    }

    pub(crate) fn of_document(document: &Document) -> Self {
        use tl::enums::DocumentAttribute as Attribute;
        let Some(tl::enums::Document::Document(document)) = &document.raw.document else {
            return Self::Document;
        };
        let mut kind = Self::Document;
        for attribute in &document.attributes {
            match attribute {
                // They can be videos as well, so nothing else matters.
                Attribute::Sticker(_) | Attribute::CustomEmoji(_) => return Self::Sticker,
                Attribute::Animated => kind = Self::Animation,
                Attribute::Video(video) if video.round_message => kind = Self::VideoNote,
                Attribute::Video(_) if kind == Self::Document => kind = Self::Video,
                Attribute::Audio(audio) if audio.voice => kind = Self::VoiceNote,
                Attribute::Audio(_) => kind = Self::Audio,
                _ => {}
            }
        }
        kind
    }
}

/// The extension that lets other programs know what is in a document.
pub(crate) fn document_extension(document: &Document) -> Option<String> {
    if let Some((_, extension)) = document.name().and_then(|name| name.rsplit_once('.')) {
        return Some(extension.to_owned());
    }
    match document.mime_type()?.split_once('/')? {
        ("audio", "mpeg") => Some("mp3".to_owned()),
        ("audio" | "video" | "image", format) => Some(format.to_owned()),
        _ => None,
    }
}
