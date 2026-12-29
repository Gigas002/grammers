// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Which files of a cache are removed.

use std::time::{Duration, SystemTime};

use grammers_session::types::PeerId;

use super::CachedFile;
use crate::media::FileKind;

#[cfg(test)]
mod tests;

/// What to remove from a [`FileCache`](super::FileCache): the files that weren't used for the
/// longest time, until the rest is within the limits.
///
/// By default, it's the same as in TDLib.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use grammers_client::client::CacheLimits;
///
/// let limits = CacheLimits {
///     size: 2 * 1024 * 1024 * 1024,
///     ..CacheLimits::none()
/// };
/// # assert_eq!(limits.keep_recent, Duration::from_secs(60 * 60));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheLimits {
    /// How many bytes there can be in total.
    pub size: u64,
    /// How many files there can be.
    pub count: usize,
    /// For how long files are kept after they were last used.
    pub age: Duration,
    /// Files that were used in this time are kept, even if there are too many, because they may
    /// still be open.
    pub keep_recent: Duration,
    /// The only kinds that count and that are removed.
    pub kinds: Vec<FileKind>,
    /// The only chats whose files count and are removed, or all files without it.
    pub chats: Option<Vec<PeerId>>,
    /// The chats whose files don't count and are kept.
    pub except_chats: Vec<PeerId>,
}

/// What an application shows everywhere, so it would soon be downloaded again.
const SHOWN_EVERYWHERE: [FileKind; 3] = [
    FileKind::Sticker,
    FileKind::Thumbnail,
    FileKind::ProfilePhoto,
];

const HOUR: Duration = Duration::from_secs(60 * 60);

impl Default for CacheLimits {
    /// 100 MiB, 40,000 files and 23 hours, for everything except for stickers, thumbnails and
    /// profile photos.
    fn default() -> Self {
        let mut kinds = FileKind::ALL.to_vec();
        kinds.retain(|kind| !SHOWN_EVERYWHERE.contains(kind));
        Self {
            size: 100 * 1024 * 1024,
            count: 40_000,
            age: 23 * HOUR,
            kinds,
            ..Self::none()
        }
    }
}

impl CacheLimits {
    /// Keeps everything.
    pub fn none() -> Self {
        Self {
            size: u64::MAX,
            count: usize::MAX,
            age: Duration::MAX,
            keep_recent: HOUR,
            kinds: FileKind::ALL.to_vec(),
            chats: None,
            except_chats: Vec::new(),
        }
    }

    /// Removes everything, even if it's being used.
    pub fn nothing() -> Self {
        Self {
            size: 0,
            count: 0,
            keep_recent: Duration::ZERO,
            ..Self::none()
        }
    }

    fn applies_to(&self, file: &CachedFile) -> bool {
        let is_of = |chats: &[PeerId]| file.chat.is_some_and(|chat| chats.contains(&chat));
        self.kinds.contains(&file.kind)
            && self.chats.as_deref().is_none_or(is_of)
            && !is_of(&self.except_chats)
    }

    /// Chooses which of the files to remove.
    pub(super) fn exceeding(&self, mut files: Vec<CachedFile>, now: SystemTime) -> Vec<CachedFile> {
        files.retain(|file| self.applies_to(file));
        files.sort_by_key(|file| file.last_used);
        let mut size: u64 = files.iter().map(|file| file.size).sum();
        let mut count = files.len();
        files.retain(|file| {
            // It's in the future if the clock was changed.
            let unused = now.duration_since(file.last_used).unwrap_or_default();
            let is_recent = unused < self.keep_recent;
            let is_exceeding = size > self.size || count > self.count || unused > self.age;
            let is_removed = !is_recent && is_exceeding;
            if is_removed {
                size -= file.size;
                count -= 1;
            }
            is_removed
        });
        files
    }
}
