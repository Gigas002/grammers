// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::path::PathBuf;

use super::*;

const NOW: Duration = Duration::from_secs(1_000_000);

/// A file of a number of bytes that was used some hours ago.
fn file(size: u64, hours: u32) -> CachedFile {
    CachedFile {
        path: PathBuf::new(),
        kind: FileKind::Video,
        chat: None,
        size,
        last_used: SystemTime::UNIX_EPOCH + NOW - hours * HOUR,
    }
}

/// The sizes of the files that are removed.
fn removed(limits: &CacheLimits, files: Vec<CachedFile>) -> Vec<u64> {
    let files = limits.exceeding(files, SystemTime::UNIX_EPOCH + NOW);
    files.iter().map(|file| file.size).collect()
}

#[test]
fn the_files_that_are_used_the_least_are_removed() {
    let files = vec![file(1, 2), file(2, 4), file(4, 0), file(8, 3)];
    let none = CacheLimits::none;
    assert!(removed(&none(), files.clone()).is_empty());

    let size = |size| CacheLimits { size, ..none() };
    assert!(removed(&size(15), files.clone()).is_empty());
    assert_eq!(removed(&size(14), files.clone()), [2]);
    assert_eq!(removed(&size(12), files.clone()), [2, 8]);
    // One was used now, so it stays although there isn't enough space.
    assert_eq!(removed(&size(0), files.clone()), [2, 8, 1]);

    let count = CacheLimits { count: 2, ..none() };
    assert_eq!(removed(&count, files.clone()), [2, 8]);

    let age = 2 * HOUR;
    let age = CacheLimits { age, ..none() };
    assert_eq!(removed(&age, files.clone()), [2, 8]);

    let mut files = files;
    files.push(file(0, 0));
    assert_eq!(removed(&CacheLimits::nothing(), files).len(), 5);
}

#[test]
fn files_from_the_future_are_recent() {
    let mut file = file(1, 0);
    file.last_used += HOUR;
    let size = 0;
    let limits = CacheLimits {
        size,
        ..CacheLimits::none()
    };
    assert!(removed(&limits, vec![file.clone()]).is_empty());
    assert_eq!(removed(&CacheLimits::nothing(), vec![file]), [1]);
}

#[test]
fn some_files_do_not_count() {
    let (a, b) = (PeerId::user_unchecked(1), PeerId::user_unchecked(2));
    let from = |size, chat| CachedFile {
        chat,
        ..file(size, 5)
    };
    let mut files = vec![from(1, None), from(2, Some(a)), from(4, Some(b))];
    files.push(CachedFile {
        kind: FileKind::Sticker,
        ..file(8, 5)
    });
    let nothing = CacheLimits::nothing;

    let default = CacheLimits {
        size: 0,
        ..CacheLimits::default()
    };
    assert_eq!(removed(&default, files.clone()), [1, 2, 4]);

    let kinds = vec![FileKind::Sticker];
    let limits = CacheLimits { kinds, ..nothing() };
    assert_eq!(removed(&limits, files.clone()), [8]);

    let chats = Some(vec![a]);
    let limits = CacheLimits { chats, ..nothing() };
    assert_eq!(removed(&limits, files.clone()), [2]);

    let except_chats = vec![a];
    let limits = CacheLimits {
        except_chats,
        ..nothing()
    };
    assert_eq!(removed(&limits, files.clone()), [1, 4, 8]);

    // What doesn't count doesn't use the space of the others.
    let limits = CacheLimits {
        size: 4,
        chats: Some(vec![b]),
        ..CacheLimits::none()
    };
    assert!(removed(&limits, files).is_empty());
}
