// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in directory where downloaded files are kept, so that they are only downloaded once.

#![cfg(feature = "file-cache")]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, SystemTime};
use std::{fmt, fs, io};

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerId;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::spawn_blocking;

use super::Client;
use crate::media::{Downloadable, FileKind};
use crate::utils::generate_random_id;

mod limits;
mod names;

pub use limits::CacheLimits;

#[cfg(test)]
mod tests;

/// Downloads that didn't write anything for this long aren't running anymore.
const ABANDONED_AFTER: Duration = Duration::from_secs(60 * 60);

/// A directory where downloaded files are kept.
///
/// The files belong to it, but it never changes others that are in the same directory. It's cheap to
/// clone, and all of them have the same files.
///
/// # Examples
///
/// ```
/// # async fn f(message: grammers_client::message::Message, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
/// use grammers_client::client::{CacheLimits, FileCache};
///
/// let cache = FileCache::open(&client, "/home/username/.cache/app").await?;
/// if let Some(media) = message.media() {
///     // Only the first time takes a while.
///     let path = cache.download(&media, Some(message.peer_id())).await?;
///     println!("It's at {}", path.display());
/// }
///
/// // Every now and then:
/// let removed = cache.clean(CacheLimits::default()).await?;
/// println!("{} bytes less", removed.total.size);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct FileCache(Arc<Inner>);

struct Inner {
    client: Client,
    directory: PathBuf,
    /// Where each file is, unless something else removed it.
    paths: Mutex<HashMap<String, PathBuf>>,
    /// Who downloads a file, for others that need the same one to wait.
    downloads: Mutex<HashMap<String, Weak<AsyncMutex<()>>>>,
}

impl fmt::Debug for FileCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileCache")
            .field("directory", &self.0.directory)
            .finish_non_exhaustive()
    }
}

/// A file in a [`FileCache`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedFile {
    pub path: PathBuf,
    pub kind: FileKind,
    /// The chat that it was downloaded from first, if it was given.
    pub chat: Option<PeerId>,
    /// In bytes.
    pub size: u64,
    /// When it was downloaded, or asked for again.
    pub last_used: SystemTime,
}

/// How much space some files use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheUsage {
    pub count: usize,
    /// In bytes.
    pub size: u64,
}

/// How much space the files of a [`FileCache`] use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheStatistics {
    pub total: CacheUsage,
    pub by_kind: BTreeMap<FileKind, CacheUsage>,
    /// Files that aren't from a chat are in `None`.
    pub by_chat: HashMap<Option<PeerId>, CacheUsage>,
}

impl<'a> FromIterator<&'a CachedFile> for CacheStatistics {
    fn from_iter<I: IntoIterator<Item = &'a CachedFile>>(files: I) -> Self {
        let mut statistics = Self::default();
        for file in files {
            for usage in [
                &mut statistics.total,
                statistics.by_kind.entry(file.kind).or_default(),
                statistics.by_chat.entry(file.chat).or_default(),
            ] {
                usage.count += 1;
                usage.size += file.size;
            }
        }
        statistics
    }
}

impl FileCache {
    /// Opens the cache in a directory, which is created if it doesn't exist.
    ///
    /// # Errors
    ///
    /// If the directory can't be created or read.
    pub async fn open<P: Into<PathBuf>>(client: &Client, directory: P) -> io::Result<Self> {
        let directory = directory.into();
        let (directory, files) = blocking(move || {
            fs::create_dir_all(&directory)?;
            let files = Found::in_directory(&directory)?.files;
            Ok((directory, files))
        })
        .await?;
        let paths = files.into_iter().map(|(key, file)| (key, file.path));
        Ok(Self(Arc::new(Inner {
            client: client.clone(),
            directory,
            paths: Mutex::new(paths.collect()),
            downloads: Mutex::default(),
        })))
    }

    /// Returns where a file is, if it was downloaded already.
    ///
    /// # Errors
    ///
    /// If the file can't be read.
    pub async fn get<D: Downloadable>(&self, media: &D) -> io::Result<Option<PathBuf>> {
        match names::key(media) {
            Some(key) => self.get_by_key(&key).await,
            None => Ok(None),
        }
    }

    async fn get_by_key(&self, key: &str) -> io::Result<Option<PathBuf>> {
        let Some(path) = lock(&self.0.paths).get(key).cloned() else {
            return Ok(None);
        };
        let used = path.clone();
        match blocking(move || mark_as_used(&used)).await {
            Ok(()) => Ok(Some(path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                lock(&self.0.paths).remove(key);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Returns where a file is, after downloading it if it wasn't yet.
    ///
    /// The chat is only needed to know how much space each one uses, and to remove its files. If
    /// the same file is asked for several times at once, it's downloaded once.
    ///
    /// # Errors
    ///
    /// If it can't be downloaded or written, or if there's nothing to download, for example because
    /// it's a tiny thumbnail that was already received.
    pub async fn download<D: Downloadable>(
        &self,
        media: &D,
        chat: Option<PeerId>,
    ) -> Result<PathBuf, InvocationError> {
        let key = names::key(media).ok_or(InvocationError::Dropped(
            "the media has no file that can be kept",
        ))?;
        let download = self.download_of(&key);
        let _downloading = download.lock().await;
        if let Some(path) = self.get_by_key(&key).await? {
            return Ok(path);
        }

        let path = self.0.directory.join(names::path(media, &key, chat));
        let partial = Partial(names::partial_path(&path, generate_random_id()));
        let directory = path.parent().unwrap_or(&self.0.directory).to_owned();
        blocking(move || fs::create_dir_all(directory)).await?;
        self.0.client.download_media(media, &partial.0).await?;
        let complete = path.clone();
        blocking(move || fs::rename(&partial.0, complete)).await?;
        lock(&self.0.paths).insert(key, path.clone());
        Ok(path)
    }

    /// The download of a file, which only one can do at a time.
    fn download_of(&self, key: &str) -> Arc<AsyncMutex<()>> {
        let mut downloads = lock(&self.0.downloads);
        if let Some(download) = downloads.get(key).and_then(Weak::upgrade) {
            return download;
        }
        downloads.retain(|_, download| download.strong_count() > 0);
        let download = Arc::default();
        downloads.insert(key.to_owned(), Arc::downgrade(&download));
        download
    }

    /// Removes a file, and returns whether it was there.
    ///
    /// # Errors
    ///
    /// If the file can't be removed.
    pub async fn remove<D: Downloadable>(&self, media: &D) -> io::Result<bool> {
        let path = names::key(media).and_then(|key| lock(&self.0.paths).remove(&key));
        match path {
            Some(path) => blocking(move || remove_file(&path)).await,
            None => Ok(false),
        }
    }

    /// Lists the files, in no particular order.
    ///
    /// # Errors
    ///
    /// If the directory can't be read.
    pub async fn files(&self) -> io::Result<Vec<CachedFile>> {
        let cache = Arc::clone(&self.0);
        let found = blocking(move || Found::in_directory(&cache.directory)).await?;
        Ok(found.files.into_iter().map(|(_, file)| file).collect())
    }

    /// Counts how much space the files use.
    ///
    /// # Errors
    ///
    /// If the directory can't be read.
    pub async fn statistics(&self) -> io::Result<CacheStatistics> {
        Ok(self.files().await?.iter().collect())
    }

    /// Removes the files that exceed the limits, and returns how much space they used.
    ///
    /// Downloads that were never completed are always removed, but they aren't counted.
    ///
    /// # Errors
    ///
    /// If the directory can't be read, or if a file can't be removed.
    pub async fn clean(&self, limits: CacheLimits) -> io::Result<CacheStatistics> {
        let cache = Arc::clone(&self.0);
        blocking(move || {
            let found = Found::in_directory(&cache.directory)?;
            for partial in &found.abandoned {
                remove_file(partial)?;
            }
            let files = found.files.into_iter().map(|(_, file)| file).collect();
            let files = limits.exceeding(files, SystemTime::now());
            for file in &files {
                remove_file(&file.path)?;
            }
            Ok(files.iter().collect())
        })
        .await
    }
}

/// A download that isn't complete, whose file is removed if it fails or if it's cancelled.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        // It has another name if it was completed.
        let _ = fs::remove_file(&self.0);
    }
}

/// What is in the directory of a cache.
#[derive(Default)]
struct Found {
    files: Vec<(String, CachedFile)>,
    abandoned: Vec<PathBuf>,
}

impl Found {
    fn in_directory(directory: &Path) -> io::Result<Self> {
        let mut found = Self::default();
        for (kind, name) in names::directories() {
            let entries = match fs::read_dir(directory.join(name)) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                match found.add(kind, &entry?) {
                    // Someone else removed it.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    result => result?,
                }
            }
        }
        Ok(found)
    }

    fn add(&mut self, kind: FileKind, entry: &fs::DirEntry) -> io::Result<()> {
        let name = entry.file_name();
        let Some(name) = name.to_str().and_then(names::parse) else {
            return Ok(());
        };
        // Links aren't followed.
        let metadata = entry.metadata()?;
        if !metadata.is_file() {
            return Ok(());
        }
        let (path, last_used) = (entry.path(), metadata.modified()?);
        match name {
            names::Name::Partial => {
                if last_used.elapsed().unwrap_or_default() > ABANDONED_AFTER {
                    self.abandoned.push(path);
                }
            }
            names::Name::Complete { key, chat } => {
                let file = CachedFile {
                    path,
                    kind,
                    chat,
                    size: metadata.len(),
                    last_used,
                };
                self.files.push((key.to_owned(), file));
            }
        }
        Ok(())
    }
}

/// When a file was read isn't always known, so it's in the time when it was modified.
fn mark_as_used(path: &Path) -> io::Result<()> {
    let file = fs::File::options().write(true).open(path)?;
    file.set_modified(SystemTime::now())
}

/// Returns whether there was a file.
fn remove_file(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Files can be slow, so other tasks have to continue in the meantime.
async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    spawn_blocking(task).await.map_err(io::Error::other)?
}

/// Nothing is left half done while they are locked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
