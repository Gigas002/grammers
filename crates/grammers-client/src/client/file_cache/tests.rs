// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::atomic::{AtomicUsize, Ordering};

use grammers_tl_types::{self as tl, Deserializable, Serializable};

use super::*;
use crate::media::{ChatPhoto, Photo};
use crate::test_server::{self, raw};

/// A directory which is removed at the end of the test.
struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new(name: &str) -> Self {
        let name = format!("grammers-cache-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MISSING: i64 = 404;

/// A client for which each photo has its identifier as many times, and how many it downloaded.
async fn client() -> (Client, Arc<AtomicUsize>) {
    let downloads = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&downloads);
    let client = test_server::client(move |_, request| {
        let request = tl::functions::upload::GetFile::from_boxed_bytes(request).unwrap();
        let id = match request.location {
            tl::enums::InputFileLocation::InputPhotoFileLocation(photo) => photo.id,
            tl::enums::InputFileLocation::InputPeerPhotoFileLocation(photo) => photo.photo_id,
            location => panic!("unexpected file: {location:?}"),
        };
        if id == MISSING {
            return Err((400, "LOCATION_INVALID"));
        }
        assert_eq!(request.offset, 0);
        count.fetch_add(1, Ordering::Relaxed);
        let file = tl::types::upload::File {
            r#type: tl::enums::storage::FileType::FileJpeg,
            mtime: 0,
            bytes: vec![id as u8; id as usize],
        };
        Ok(tl::enums::upload::File::from(file).to_bytes())
    })
    .await;
    (client, downloads)
}

fn photo(id: i64) -> Photo {
    Photo::from_raw(raw::photo(id))
}

fn profile_photo(photo_id: i64) -> ChatPhoto {
    let raw = tl::types::InputPeerPhotoFileLocation {
        big: true,
        peer: tl::enums::InputPeer::PeerSelf,
        photo_id,
    };
    ChatPhoto { raw: raw.into() }
}

fn set_last_used(path: &Path, hours: u32) {
    let file = fs::File::options().write(true).open(path).unwrap();
    let time = SystemTime::now() - hours * Duration::from_secs(60 * 60);
    file.set_modified(time).unwrap();
}

#[tokio::test]
async fn files_are_downloaded_once() {
    let directory = TempDirectory::new("once");
    let (client, downloads) = client().await;
    let cache = FileCache::open(&client, &directory.0).await.unwrap();
    let photo = photo(3);
    assert_eq!(cache.get(&photo).await.unwrap(), None);

    let chat = Some(PeerId::user_unchecked(1));
    let (a, b, c) = tokio::try_join!(
        cache.download(&photo, chat),
        cache.download(&photo, None),
        cache.download(&photo, chat),
    )
    .unwrap();
    assert!(a == b && b == c);
    assert_eq!(fs::read(&a).unwrap(), [3; 3]);
    assert_eq!(a.extension().unwrap(), "jpg");
    assert_eq!(downloads.load(Ordering::Relaxed), 1);

    // It's still there after opening the application again, and using it makes it recent.
    set_last_used(&a, 5);
    let cache = FileCache::open(&client, &directory.0).await.unwrap();
    assert_eq!(cache.get(&photo).await.unwrap(), Some(a.clone()));
    let used = cache.files().await.unwrap()[0].last_used;
    assert!(used.elapsed().unwrap_or_default() < Duration::from_secs(60 * 60));

    // It may be removed by something else.
    fs::remove_file(&a).unwrap();
    assert_eq!(cache.get(&photo).await.unwrap(), None);
    cache.download(&photo, None).await.unwrap();
    assert_eq!(downloads.load(Ordering::Relaxed), 2);

    assert!(cache.remove(&photo).await.unwrap());
    assert!(!cache.remove(&photo).await.unwrap());
    assert!(cache.files().await.unwrap().is_empty());
}

#[tokio::test]
async fn failed_downloads_leave_nothing() {
    let directory = TempDirectory::new("failed");
    let (client, _) = client().await;
    let cache = FileCache::open(&client, &directory.0).await.unwrap();
    assert!(cache.download(&photo(MISSING), None).await.is_err());
    assert!(cache.files().await.unwrap().is_empty());
    let left = fs::read_dir(directory.0.join("photos")).unwrap();
    assert_eq!(left.count(), 0);
}

#[tokio::test]
async fn only_its_own_files_are_removed() {
    let directory = TempDirectory::new("own");
    let (client, _) = client().await;
    let cache = FileCache::open(&client, &directory.0).await.unwrap();
    let chat = PeerId::channel_unchecked(5);
    cache.download(&photo(1), None).await.unwrap();
    let old = cache.download(&photo(2), Some(chat)).await.unwrap();
    cache.download(&profile_photo(4), Some(chat)).await.unwrap();

    let photos = directory.0.join("photos");
    let foreign = [
        directory.0.join("notes.txt"),
        directory.0.join("photo-0000000000000001.jpg"),
        photos.join("holidays.jpg"),
    ];
    let running = names::partial_path(&old, 1);
    let abandoned = names::partial_path(&old, 2);
    for path in foreign.iter().chain([&running, &abandoned]) {
        fs::write(path, "content").unwrap();
    }
    set_last_used(&abandoned, 5);
    fs::create_dir(photos.join("photo-0000000000000009.jpg")).unwrap();

    let usage = |count, size| CacheUsage { count, size };
    let statistics = cache.statistics().await.unwrap();
    assert_eq!(statistics.total, usage(3, 7));
    assert_eq!(statistics.by_kind[&FileKind::Photo], usage(2, 3));
    assert_eq!(statistics.by_kind[&FileKind::ProfilePhoto], usage(1, 4));
    assert_eq!(statistics.by_chat[&None], usage(1, 1));
    assert_eq!(statistics.by_chat[&Some(chat)], usage(2, 6));

    set_last_used(&old, 5);
    let limits = CacheLimits {
        size: 0,
        ..CacheLimits::none()
    };
    let removed = cache.clean(limits).await.unwrap();
    assert_eq!(removed.total, usage(1, 2));
    assert!(!old.exists() && !abandoned.exists() && running.exists());
    assert_eq!(cache.get(&photo(2)).await.unwrap(), None);
    assert!(cache.get(&photo(1)).await.unwrap().is_some());

    let removed = cache.clean(CacheLimits::nothing()).await.unwrap();
    assert_eq!(removed.total, usage(2, 5));
    assert!(foreign.iter().all(|path| path.exists()));
    assert!(photos.join("photo-0000000000000009.jpg").exists());
}
