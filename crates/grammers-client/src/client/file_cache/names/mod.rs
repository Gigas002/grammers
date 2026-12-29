// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! The names of the files in a cache, which say everything about them.
//!
//! A file is at `videos/document-000000000000002a_in-1001234.mp4`: its kind, its identifier, the
//! chat it's from and its extension. Whatever has another name isn't from the cache.

use std::path::{Path, PathBuf};

use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use crate::media::{Downloadable, FileKind};

#[cfg(test)]
mod tests;

/// The end of the names of the files that aren't complete.
const PARTIAL: &str = "part";
const MAX_EXTENSION: usize = 10;

fn directory_of(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Photo => "photos",
        FileKind::Video => "videos",
        FileKind::Animation => "animations",
        FileKind::VoiceNote => "voice_notes",
        FileKind::VideoNote => "video_notes",
        FileKind::Audio => "music",
        FileKind::Sticker => "stickers",
        FileKind::Document => "documents",
        FileKind::Thumbnail => "thumbnails",
        FileKind::ProfilePhoto => "profile_photos",
    }
}

/// Every directory where there may be files.
pub(super) fn directories() -> impl Iterator<Item = (FileKind, &'static str)> {
    FileKind::ALL
        .map(|kind| (kind, directory_of(kind)))
        .into_iter()
}

/// What identifies a file, which is the same wherever it's found.
///
/// There's none if it isn't in Telegram's servers, but in what was already received.
pub(super) fn key<D: Downloadable>(media: &D) -> Option<String> {
    use tl::enums::InputFileLocation as Location;
    let (name, id, size) = match media.to_raw_input_location()? {
        Location::InputPhotoFileLocation(photo) => ("photo", photo.id, photo.thumb_size),
        Location::InputDocumentFileLocation(file) => ("document", file.id, file.thumb_size),
        Location::InputPeerPhotoFileLocation(photo) => {
            let size = if photo.big { "big" } else { "small" };
            ("profile", photo.photo_id, size.to_owned())
        }
        _ => return None,
    };
    let mut key = format!("{name}-{id:016x}");
    if !size.is_empty() {
        key.push('-');
        key.push_str(&size);
    }
    // The size is from Telegram, and it's part of a path.
    is_key(&key).then_some(key)
}

fn is_key(key: &str) -> bool {
    let mut parts = key.split('-');
    let name = parts.next();
    let id = parts.next().unwrap_or_default();
    let size = parts.next();
    matches!(name, Some("photo" | "document" | "profile"))
        && id.len() == 16
        && id.bytes().all(|byte| byte.is_ascii_hexdigit())
        && size.is_none_or(|size| is_simple(size, 8))
        && parts.next().is_none()
}

fn is_simple(text: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Where a file is kept, from the directory of the cache.
pub(super) fn path<D: Downloadable>(media: &D, key: &str, chat: Option<PeerId>) -> PathBuf {
    let mut name = key.to_owned();
    if let Some(chat) = chat.and_then(PeerId::bot_api_dialog_id) {
        name.push_str(&format!("_in{chat}"));
    }
    if let Some(extension) = media.file_extension() {
        let extension = extension.to_ascii_lowercase();
        if is_simple(&extension, MAX_EXTENSION) && extension != PARTIAL {
            name.push('.');
            name.push_str(&extension);
        }
    }
    Path::new(directory_of(media.file_kind())).join(name)
}

/// Where a file is until it's complete. Each download has its own.
pub(super) fn partial_path(path: &Path, id: i64) -> PathBuf {
    let mut name = path.to_owned().into_os_string();
    name.push(format!(".{id:016x}.{PARTIAL}"));
    name.into()
}

/// What the name of a file says.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Name<'a> {
    Complete { key: &'a str, chat: Option<PeerId> },
    Partial,
}

/// Returns `None` if the file isn't from the cache.
pub(super) fn parse(name: &str) -> Option<Name<'_>> {
    if let Some(rest) = name
        .strip_suffix(PARTIAL)
        .and_then(|name| name.strip_suffix('.'))
    {
        let (name, id) = rest.rsplit_once('.')?;
        let is_own = id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
        let is_partial = is_own && matches!(parse(name)?, Name::Complete { .. });
        return is_partial.then_some(Name::Partial);
    }
    let name = match name.split_once('.') {
        Some((name, extension)) => is_simple(extension, MAX_EXTENSION).then_some(name)?,
        None => name,
    };
    let (key, chat) = match name.split_once("_in") {
        Some((key, chat)) => {
            let chat = PeerId::from_bot_api_dialog_id(chat.parse().ok()?)?;
            (key, Some(chat))
        }
        None => (name, None),
    };
    is_key(key).then_some(Name::Complete { key, chat })
}
