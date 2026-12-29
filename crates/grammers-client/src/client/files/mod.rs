// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

#[cfg(feature = "transfers")]
use std::future::Future;
#[cfg(feature = "transfers")]
use std::pin::Pin;
use std::sync::Arc;
#[cfg(feature = "fs")]
use std::sync::Mutex;
#[cfg(feature = "transfers")]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(feature = "fs")]
use std::{io::SeekFrom, path::Path};

#[cfg(feature = "fs")]
use futures_util::stream;
use futures_util::stream::{FuturesUnordered, StreamExt as _};
use grammers_mtsender::{FileConnection, InvocationError};
use grammers_tl_types as tl;
use tokio::io::{self, AsyncRead, AsyncReadExt};
use tokio::sync::Mutex as AsyncMutex;
#[cfg(feature = "fs")]
use tokio::{
    fs,
    io::{AsyncSeekExt, AsyncWriteExt},
};

#[cfg(feature = "cdn")]
mod cdn;

use super::Client;
use crate::media::{Downloadable, Uploaded};
use crate::utils::generate_random_id;

pub const MIN_CHUNK_SIZE: i32 = 4 * 1024;
pub const MAX_CHUNK_SIZE: i32 = 512 * 1024;
/// A request to download can't cross a multiple of this size.
const DOWNLOAD_BLOCK_SIZE: i64 = 1024 * 1024;
const BIG_FILE_SIZE: usize = 10 * 1024 * 1024;
/// How many parts of a large file are transferred at the same time, at least.
const MIN_WORKER_COUNT: usize = 4;
/// The server waits less if it has the next request of a connection already.
const WORKERS_PER_CONNECTION: usize = 2;

/// Shared cancellation token for resumable downloads and uploads (`transfers` feature).
#[cfg(feature = "transfers")]
#[derive(Clone, Debug, Default)]
pub struct TransferCancel {
    cancelled: Arc<AtomicBool>,
}

#[cfg(feature = "transfers")]
impl TransferCancel {
    /// Creates an active (non-cancelled) token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation of any transfer observing this token.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Returns `true` if cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// Progress snapshot emitted during downloads and uploads (`transfers` feature).
#[cfg(feature = "transfers")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferProgress {
    /// Cumulative bytes transferred so far.
    pub transferred_bytes: u64,
    /// Total expected byte length, when known.
    pub total_bytes: Option<u64>,
}

/// Async callback invoked when Telegram returns `FILE_REFERENCE_EXPIRED` / `FILEREF_UPGRADE_NEEDED`
/// so the caller can refetch the source message/peer and supply a fresh `InputFileLocation`.
#[cfg(feature = "transfers")]
pub type FileReferenceRefresher = Arc<
    dyn Fn() -> Pin<
            Box<dyn Future<Output = Result<tl::enums::InputFileLocation, InvocationError>> + Send>,
        > + Send
        + Sync,
>;

/// Progress callback invoked after each transferred chunk (`transfers` feature).
#[cfg(feature = "transfers")]
pub type TransferProgressCallback = Arc<dyn Fn(TransferProgress) + Send + Sync>;

/// Options controlling [`Client::upload_stream_with_options`] and [`Client::upload_file_with_options`].
#[cfg(feature = "transfers")]
#[derive(Clone, Default)]
pub struct UploadOptions {
    /// Optional cancellation token checked before each uploaded part.
    pub cancel: Option<TransferCancel>,
    /// Optional maximum allowed byte size; uploads exceeding this fail immediately without reading.
    pub max_bytes: Option<u64>,
    /// Optional progress callback fired as parts complete.
    pub on_progress: Option<TransferProgressCallback>,
}

#[cfg(feature = "transfers")]
pub(crate) fn is_file_reference_error(name: &str) -> bool {
    name.starts_with("FILE_REFERENCE_") || name == "FILEREF_UPGRADE_NEEDED"
}

fn worker_count(connections: usize) -> usize {
    (connections * WORKERS_PER_CONNECTION).max(MIN_WORKER_COUNT)
}

fn extract_file_bytes(file: tl::enums::upload::File) -> Result<Vec<u8>, InvocationError> {
    match file {
        tl::enums::upload::File::File(f) => Ok(f.bytes),
        tl::enums::upload::File::CdnRedirect(_) => Err(InvocationError::Io(io::Error::new(
            io::ErrorKind::Unsupported,
            "CDN redirect is not supported when cdn_supported = false",
        ))),
    }
}

/// Iterator returned by [`Client::iter_download`].
pub struct DownloadIter {
    client: Client,
    done: bool,
    size: Option<usize>,
    variant: DownloadIterVariant,
    dc_id: Option<i32>,
    connection: FileConnection,
    /// Set after being redirected to the CDN, so that it's only done once.
    #[cfg(feature = "cdn")]
    cdn_file: Option<cdn::CdnFile>,
    #[cfg(feature = "transfers")]
    range_start: Option<i64>,
    #[cfg(feature = "transfers")]
    range_end: Option<i64>,
    #[cfg(feature = "transfers")]
    emitted_bytes: u64,
    #[cfg(feature = "transfers")]
    max_bytes: Option<u64>,
    #[cfg(feature = "transfers")]
    cancel: Option<TransferCancel>,
    #[cfg(feature = "transfers")]
    on_progress: Option<TransferProgressCallback>,
    #[cfg(feature = "transfers")]
    file_ref_refresher: Option<FileReferenceRefresher>,
}

enum DownloadIterVariant {
    Request(tl::functions::upload::GetFile),
    PreDownloaded(Vec<u8>),
    PreFailed(io::Error),
}

impl DownloadIter {
    /// Changes the chunk size, in bytes, used to make requests. Useful if you only need to get a
    /// small part of a file. By default, `MAX_CHUNK_SIZE` is used.
    ///
    /// # Panics
    ///
    /// Panics if `size` is not divisible by `MIN_CHUNK_SIZE`, or if `size` is not in contained in
    /// the range `MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE`.
    pub fn chunk_size(mut self, size: i32) -> Self {
        assert!((MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&size) && size % MIN_CHUNK_SIZE == 0);
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.limit = size;
        }
        self
    }

    /// Skips `n` chunks to start downloading a different offset from the file. If you want to
    /// skip less data, modify the `chunk_size` before calling this method, and then reset it to
    /// any value you want.
    pub fn skip_chunks(mut self, n: i32) -> Self {
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.offset += request.limit as i64 * (n as i64);
        }
        self
    }

    /// Enables or disables downloads from Telegram's CDN, which has the popular files of large
    /// public channels. Requires the opt-in `cdn` Cargo feature. Defaults to `false`.
    ///
    /// Its servers are run by third parties, so the files are encrypted and their hashes verified,
    /// but they can still see the address that the connection comes from. They aren't told who the
    /// user is.
    #[cfg(feature = "cdn")]
    pub fn cdn_supported(mut self, enabled: bool) -> Self {
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.cdn_supported = enabled;
        }
        self
    }

    /// Starts downloading from `offset` bytes (must be non-negative and divisible by `MIN_CHUNK_SIZE`).
    #[cfg(feature = "transfers")]
    pub fn from_offset(mut self, offset: i64) -> Result<Self, io::Error> {
        if offset < 0 || offset % i64::from(MIN_CHUNK_SIZE) != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "download offset {offset} must be non-negative and divisible by {MIN_CHUNK_SIZE}"
                ),
            ));
        }
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.offset = offset;
            request.precise = true;
        }
        self.range_start = Some(offset);
        self.emitted_bytes = offset as u64;
        Ok(self)
    }

    /// Streams an arbitrary half-open byte range `[start, end_exclusive)`.
    ///
    /// Underlying MTProto requests are aligned to `MIN_CHUNK_SIZE` boundaries with `precise = true`,
    /// and leading/trailing bytes outside `[start, end_exclusive)` are trimmed transparently.
    #[cfg(feature = "transfers")]
    pub fn byte_range(mut self, start: i64, end_exclusive: i64) -> Result<Self, io::Error> {
        if start < 0 || end_exclusive < start {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid byte range [{start}, {end_exclusive})"),
            ));
        }
        let aligned_start = (start / i64::from(MIN_CHUNK_SIZE)) * i64::from(MIN_CHUNK_SIZE);
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.offset = aligned_start;
            request.precise = true;
        }
        self.range_start = Some(start);
        self.range_end = Some(end_exclusive);
        if start == end_exclusive {
            self.done = true;
        }
        Ok(self)
    }

    /// Sets a hard upper bound on bytes yielded by this iterator.
    #[cfg(feature = "transfers")]
    pub fn max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = Some(max_bytes);
        self
    }

    /// Attaches a [`TransferCancel`] token checked before and after each fetched chunk.
    #[cfg(feature = "transfers")]
    pub fn cancel_token(mut self, token: TransferCancel) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Attaches a progress callback invoked after each yielded chunk.
    #[cfg(feature = "transfers")]
    pub fn on_progress<F>(mut self, callback: F) -> Self
    where
        F: Fn(TransferProgress) + Send + Sync + 'static,
    {
        self.on_progress = Some(Arc::new(callback));
        self
    }

    /// Attaches an async hook invoked once per chunk when Telegram returns
    /// `FILE_REFERENCE_EXPIRED` / `FILE_REFERENCE_INVALID` / `FILEREF_UPGRADE_NEEDED`.
    #[cfg(feature = "transfers")]
    pub fn on_file_reference_expired<F, Fut>(mut self, refresher: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut:
            Future<Output = Result<tl::enums::InputFileLocation, InvocationError>> + Send + 'static,
    {
        self.file_ref_refresher = Some(Arc::new(move || Box::pin(refresher())));
        self
    }

    #[cfg(feature = "transfers")]
    fn check_cancel(&self) -> Result<(), InvocationError> {
        if self
            .cancel
            .as_ref()
            .is_some_and(TransferCancel::is_cancelled)
        {
            return Err(InvocationError::Io(io::Error::new(
                io::ErrorKind::Interrupted,
                "download cancelled",
            )));
        }
        Ok(())
    }

    #[cfg(feature = "transfers")]
    fn apply_range_and_limits(
        &mut self,
        chunk_offset: i64,
        mut bytes: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        let mut start_trim = 0usize;
        if let Some(range_start) = self.range_start
            && chunk_offset < range_start
        {
            start_trim = (range_start - chunk_offset).min(bytes.len() as i64) as usize;
        }
        if start_trim > 0 {
            bytes.drain(..start_trim);
        }
        let effective_offset = chunk_offset + start_trim as i64;
        if let Some(range_end) = self.range_end {
            if effective_offset >= range_end {
                self.done = true;
                return Ok(None);
            }
            let remaining = (range_end - effective_offset) as usize;
            if bytes.len() >= remaining {
                bytes.truncate(remaining);
                self.done = true;
            }
        }
        if let Some(max_bytes) = self.max_bytes
            && self.emitted_bytes.saturating_add(bytes.len() as u64) > max_bytes
        {
            return Err(InvocationError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("download exceeded max_bytes guardrail ({max_bytes} bytes)"),
            )));
        }
        self.emitted_bytes = self.emitted_bytes.saturating_add(bytes.len() as u64);
        if let Some(cb) = &self.on_progress {
            let total = match (self.range_start, self.range_end) {
                (Some(s), Some(e)) => Some((e - s) as u64),
                _ => self.size.map(|s| s as u64),
            };
            cb(TransferProgress {
                transferred_bytes: self.emitted_bytes,
                total_bytes: total,
            });
        }
        if bytes.is_empty() {
            Ok(None)
        } else {
            Ok(Some(bytes))
        }
    }

    /// Asks for a part of the file, which may be the answer or in the CDN.
    async fn get_file(
        &mut self,
        request: &mut tl::functions::upload::GetFile,
    ) -> Result<tl::enums::upload::File, InvocationError> {
        let mut dc = self
            .dc_id
            .map_or_else(|| self.client.0.session.home_dc_id(), Ok)?;
        let result = self
            .client
            .invoke_in_file_dc(&mut dc, self.connection, request)
            .await;
        #[cfg(feature = "transfers")]
        let result = match (result, self.file_ref_refresher.as_ref()) {
            (Err(InvocationError::Rpc(err)), Some(refresher))
                if is_file_reference_error(&err.name) =>
            {
                request.location = refresher().await?;
                self.check_cancel()?;
                self.client
                    .invoke_in_file_dc(&mut dc, self.connection, request)
                    .await
            }
            (result, _) => result,
        };
        let file = result?;
        self.dc_id = Some(dc);
        Ok(file)
    }

    /// Downloads a part of the file.
    #[cfg(not(feature = "cdn"))]
    async fn fetch(
        &mut self,
        request: &mut tl::functions::upload::GetFile,
    ) -> Result<Vec<u8>, InvocationError> {
        extract_file_bytes(self.get_file(request).await?)
    }

    /// Downloads a part of the file, from the CDN if it's there.
    #[cfg(feature = "cdn")]
    async fn fetch(
        &mut self,
        request: &mut tl::functions::upload::GetFile,
    ) -> Result<Vec<u8>, InvocationError> {
        if let Some(bytes) = self.fetch_from_cdn(request).await? {
            return Ok(bytes);
        }
        match self.get_file(request).await? {
            tl::enums::upload::File::CdnRedirect(redirect) if request.cdn_supported => {
                self.cdn_file = Some(cdn::CdnFile::new(redirect, self.connection)?);
            }
            file => return extract_file_bytes(file),
        }
        if let Some(bytes) = self.fetch_from_cdn(request).await? {
            return Ok(bytes);
        }

        // It was just redirected there, so doing it again wouldn't help.
        request.cdn_supported = false;
        let file = self.get_file(request).await;
        request.cdn_supported = true;
        extract_file_bytes(file?)
    }

    #[cfg(feature = "cdn")]
    async fn fetch_from_cdn(
        &mut self,
        request: &tl::functions::upload::GetFile,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        let (Some(file), Some(file_dc)) = (&mut self.cdn_file, self.dc_id) else {
            return Ok(None);
        };
        let bytes = self
            .client
            .download_from_cdn(file, file_dc, request.offset, request.limit)
            .await?;
        match (&bytes, self.size) {
            (None, _) => self.cdn_file = None,
            (Some(bytes), Some(size)) => {
                let remaining = (size as u64).saturating_sub(request.offset as u64);
                if (bytes.len() as u64) < remaining.min(request.limit as u64) {
                    return Err(InvocationError::Io(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the file in the CDN is smaller than expected",
                    )));
                }
            }
            (Some(_), None) => {}
        }
        Ok(bytes)
    }

    /// Downloads the part that starts at the offset, of a file that has all of the size.
    #[cfg(feature = "fs")]
    async fn part(&mut self, offset: usize, size: usize) -> Result<Vec<u8>, InvocationError> {
        let mut request = match &self.variant {
            DownloadIterVariant::Request(request) => request.clone(),
            _ => return Err(io::Error::other("media not downloadable").into()),
        };
        request.precise = true;
        request.offset = offset as i64;
        request.limit = MAX_CHUNK_SIZE;

        let bytes = self.fetch(&mut request).await?;
        if bytes.len() < (size - offset).min(MAX_CHUNK_SIZE as usize) {
            return Err(InvocationError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file is smaller than expected",
            )));
        }
        Ok(bytes)
    }

    /// Fetch and return the next chunk.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, InvocationError> {
        if self.done {
            return Ok(None);
        }
        #[cfg(feature = "transfers")]
        self.check_cancel()?;

        // The variant is not changed until the chunk is ready to be returned. Otherwise, after an
        // error or if this future is dropped, it would seem that the file ends here.
        let mut request = match &self.variant {
            DownloadIterVariant::Request(request) => request.clone(),
            DownloadIterVariant::PreDownloaded(data) => {
                let data = data.clone();
                #[cfg(feature = "transfers")]
                let data = self.apply_range_and_limits(0, data)?;
                #[cfg(not(feature = "transfers"))]
                let data = Some(data);
                self.done = true;
                return Ok(data);
            }
            DownloadIterVariant::PreFailed(error) => {
                return Err(io::Error::new(error.kind(), error.to_string()).into());
            }
        };

        let chunk_size = i64::from(request.limit);
        let limit = chunk_size.min(DOWNLOAD_BLOCK_SIZE - request.offset % DOWNLOAD_BLOCK_SIZE);
        #[cfg(feature = "transfers")]
        let limit = self.range_end.map_or(limit, |range_end| {
            // Nothing past the end of the range is needed.
            let remaining = (range_end - request.offset) as u64;
            limit.min(remaining.next_multiple_of(MIN_CHUNK_SIZE as u64) as i64)
        });
        request.limit = limit as i32;
        // Without it, only divisors of the block size are allowed.
        request.precise |= DOWNLOAD_BLOCK_SIZE % limit != 0 || request.offset % limit != 0;

        let bytes = self.fetch(&mut request).await?;
        let done = bytes.len() < request.limit as usize
            || self
                .size
                .is_some_and(|size| request.offset as usize + bytes.len() >= size);

        #[cfg(feature = "transfers")]
        let bytes = self.apply_range_and_limits(request.offset, bytes)?;
        #[cfg(not(feature = "transfers"))]
        let bytes = Some(bytes).filter(|bytes| !bytes.is_empty());

        self.done |= done;
        request.offset += limit;
        request.limit = chunk_size as i32;
        self.variant = DownloadIterVariant::Request(request);
        Ok(bytes)
    }
}

/// Method implementations related to uploading or downloading files.
impl Client {
    /// Returns a new iterator over the contents of a media document that will be downloaded.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(downloadable: grammers_client::media::Media, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// let mut file_bytes = Vec::new();
    /// let mut download = client.iter_download(&downloadable);
    ///
    /// while let Some(chunk) = download.next().await? {
    ///     file_bytes.extend(chunk);
    /// }
    ///
    /// // The file is now downloaded in-memory, inside `file_bytes`!
    /// # Ok(())
    /// # }
    /// ```
    pub fn iter_download<D: Downloadable>(&self, downloadable: &D) -> DownloadIter {
        let (size, variant) = if let Some(data) = downloadable.to_data() {
            (Some(data.len()), DownloadIterVariant::PreDownloaded(data))
        } else if let Some(location) = downloadable.to_raw_input_location() {
            (
                downloadable.size(),
                DownloadIterVariant::Request(tl::functions::upload::GetFile {
                    precise: false,
                    cdn_supported: false,
                    location,
                    offset: 0,
                    limit: MAX_CHUNK_SIZE,
                }),
            )
        } else {
            (
                None,
                DownloadIterVariant::PreFailed(io::Error::other("media not downloadable")),
            )
        };
        DownloadIter {
            client: self.clone(),
            done: false,
            size,
            variant,
            dc_id: downloadable.dc_id(),
            connection: self.next_download_connection(),
            #[cfg(feature = "cdn")]
            cdn_file: None,
            #[cfg(feature = "transfers")]
            range_start: None,
            #[cfg(feature = "transfers")]
            range_end: None,
            #[cfg(feature = "transfers")]
            emitted_bytes: 0,
            #[cfg(feature = "transfers")]
            max_bytes: None,
            #[cfg(feature = "transfers")]
            cancel: None,
            #[cfg(feature = "transfers")]
            on_progress: None,
            #[cfg(feature = "transfers")]
            file_ref_refresher: None,
        }
    }

    /// Resumable download writing to `<path>.part` and atomically renaming to `path` on completion.
    ///
    /// If `<path>.part` already exists, resumes from the largest `MIN_CHUNK_SIZE`-aligned offset
    /// already on disk. Cancellation preserves `<path>.part` so a future call can resume.
    #[cfg(all(feature = "fs", feature = "transfers"))]
    pub async fn download_resumable<D: Downloadable, P: AsRef<Path>>(
        &self,
        downloadable: &D,
        path: P,
        cancel: Option<TransferCancel>,
        max_bytes: Option<u64>,
        on_progress: Option<TransferProgressCallback>,
    ) -> Result<(), InvocationError> {
        let path = path.as_ref();
        // Not formatted as text, because paths don't have to be valid Unicode.
        let mut part_path = path.as_os_str().to_owned();
        part_path.push(".part");
        let existing_len = match fs::metadata(&part_path).await {
            // What's there can't be from this file if it's larger.
            Ok(meta)
                if downloadable
                    .size()
                    .is_none_or(|size| meta.len() <= size as u64) =>
            {
                meta.len()
            }
            _ => 0,
        };
        let aligned_offset =
            ((existing_len / MIN_CHUNK_SIZE as u64) * MIN_CHUNK_SIZE as u64) as i64;

        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&part_path)
            .await
            .map_err(InvocationError::Io)?;
        file.set_len(aligned_offset as u64)
            .await
            .map_err(InvocationError::Io)?;
        file.seek(SeekFrom::Start(aligned_offset as u64))
            .await
            .map_err(InvocationError::Io)?;

        let mut iter = self
            .iter_download(downloadable)
            .from_offset(aligned_offset)
            .map_err(InvocationError::Io)?;
        if let Some(token) = cancel {
            iter = iter.cancel_token(token);
        }
        if let Some(limit) = max_bytes {
            iter = iter.max_bytes(limit);
        }
        if let Some(cb) = on_progress {
            iter.on_progress = Some(cb);
        }

        while let Some(chunk) = iter.next().await? {
            file.write_all(&chunk).await.map_err(InvocationError::Io)?;
        }
        file.flush().await.map_err(InvocationError::Io)?;
        drop(file);
        fs::rename(&part_path, path)
            .await
            .map_err(InvocationError::Io)?;
        Ok(())
    }

    /// Downloads a media file into the specified path.
    ///
    /// If the file already exists, it will be overwritten.
    ///
    /// This is a small wrapper around [`Client::iter_download`] for the common case of
    /// wanting to save the file locally.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(downloadable: grammers_client::media::Media, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// client.download_media(&downloadable, "/home/username/photos/holidays.jpg").await?;
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "fs")]
    pub async fn download_media<D: Downloadable, P: AsRef<Path>>(
        &self,
        downloadable: &D,
        path: P,
    ) -> Result<(), InvocationError> {
        self.download_media_from(downloadable, path, || self.iter_download(downloadable))
            .await
    }

    /// Downloads a media file like [`Client::download_media`], but from Telegram's CDN if it's there.
    ///
    /// See [`DownloadIter::cdn_supported`] to know what it is.
    #[cfg(all(feature = "fs", feature = "cdn"))]
    pub async fn download_media_with_cdn<D: Downloadable, P: AsRef<Path>>(
        &self,
        downloadable: &D,
        path: P,
    ) -> Result<(), InvocationError> {
        self.download_media_from(downloadable, path, || {
            self.iter_download(downloadable).cdn_supported(true)
        })
        .await
    }

    #[cfg(feature = "fs")]
    async fn download_media_from<D: Downloadable, P: AsRef<Path>>(
        &self,
        downloadable: &D,
        path: P,
        iter_download: impl Fn() -> DownloadIter,
    ) -> Result<(), InvocationError> {
        match downloadable.size() {
            Some(size) if size > BIG_FILE_SIZE && downloadable.to_data().is_none() => {
                let workers = worker_count(self.0.configuration.download_connections);
                let workers = (0..workers).map(|_| iter_download()).collect();
                Client::load_concurrently(path, workers, size).await
            }
            _ => Ok(Client::load(path, &mut iter_download()).await?),
        }
    }

    #[cfg(feature = "fs")]
    async fn load<P: AsRef<Path>>(path: P, download: &mut DownloadIter) -> Result<(), io::Error> {
        let mut file = fs::File::create(path).await?;
        while let Some(chunk) = download.next().await.map_err(io::Error::other)? {
            file.write_all(&chunk).await?;
        }
        // Files are written in the background, and errors are only known after waiting for it.
        file.flush().await
    }

    /// Downloads several parts of a file of a known size at once, one for each of the `workers`.
    #[cfg(feature = "fs")]
    async fn load_concurrently<P: AsRef<Path>>(
        path: P,
        workers: Vec<DownloadIter>,
        size: usize,
    ) -> Result<(), InvocationError> {
        // Allocate
        let mut file = fs::File::create(path).await.map_err(InvocationError::Io)?;
        file.set_len(size as u64)
            .await
            .map_err(InvocationError::Io)?;

        let offsets = &Mutex::new((0..size).step_by(MAX_CHUNK_SIZE as usize));
        let workers = workers.into_iter().map(|worker| {
            Box::pin(stream::unfold(worker, async |mut worker| {
                let offset = offsets.lock().unwrap().next()?;
                let part = worker.part(offset, size).await;
                Some((part.map(|bytes| (offset as u64, bytes)), worker))
            }))
        });
        let mut parts = stream::select_all(workers);

        let mut pos = 0;
        while let Some(part) = parts.next().await {
            let (offset, data) = part?;
            if offset != pos {
                file.seek(SeekFrom::Start(offset)).await?;
            }
            file.write_all(&data).await?;
            pos = offset + data.len() as u64;
        }
        file.flush().await?;
        Ok(())
    }

    async fn upload_part<R: tl::RemoteCall<Return = bool>>(
        &self,
        connection: FileConnection,
        part: &R,
    ) -> Result<(), io::Error> {
        let home_dc_id = self.0.session.home_dc_id().map_err(io::Error::other)?;
        let handle = &self.0.handle;
        match handle.invoke_for_files(home_dc_id, connection, part).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(io::Error::other("server failed to store uploaded data")),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    /// Uploads an async stream to Telegram servers.
    ///
    /// The file is not sent to any peer, but can be used as media when sending messages for a
    /// certain period of time (less than a day). You can use this uploaded file multiple times.
    ///
    /// Refer to [`InputMessage`] to learn more uses for `uploaded_file`.
    ///
    /// The stream size must be known beforehand. If this is not possible, you might need to
    /// process the entire async stream to determine its size, and then use the size and the
    /// downloaded buffer.
    ///
    /// The stream size may be less or equal to the actual length of the stream, but not more.
    /// If it's less, you may continue to read from the stream after the method returns.
    /// If it's more, the method will fail because it does not have enough data to read.
    /// It will also fail if it's zero, because Telegram does not support empty files.
    ///
    /// Note that Telegram uses the file name in certain methods, for example, to make sure the
    /// file is an image when trying to use send the file as photo media, so it is important that
    /// the file name at least uses the right extension, even if the name is a dummy value.
    /// If the input file name is empty, the non-empty dummy value "a" will be used instead.
    /// Because it has no extension, you may not be able to use the file in certain methods.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(peer: grammers_session::types::PeerRef, client: grammers_client::Client, some_vec: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::message::InputMessage;
    ///
    /// // In-memory `Vec<u8>` buffers can be used as async streams
    /// let size = some_vec.len();
    /// let mut stream = std::io::Cursor::new(some_vec);
    /// let uploaded_file = client.upload_stream(&mut stream, size, "sleep.jpg".to_string()).await?;
    ///
    /// client.send_message(peer, InputMessage::new().text("Zzz...").photo(uploaded_file)).await?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`InputMessage`]: crate::message::InputMessage
    pub async fn upload_stream<S: AsyncRead + Unpin>(
        &self,
        stream: &mut S,
        size: usize,
        name: String,
    ) -> Result<Uploaded, io::Error> {
        let file_id = generate_random_id();
        let name = if name.is_empty() {
            "a".to_string()
        } else {
            name
        };

        let big_file = size > BIG_FILE_SIZE;
        let parts = PartStream::new(stream, size)?;
        let total_parts = parts.total_parts();

        if big_file {
            let parts = Arc::new(parts);
            let mut tasks = FuturesUnordered::new();
            for _ in 0..worker_count(self.0.configuration.upload_connections) {
                let handle = self.clone();
                let connection = self.next_upload_connection();
                let parts = Arc::clone(&parts);
                let task = async move {
                    while let Some((part, bytes)) = parts.next_part().await? {
                        let request = tl::functions::upload::SaveBigFilePart {
                            file_id,
                            file_part: part,
                            file_total_parts: total_parts,
                            bytes,
                        };
                        handle.upload_part(connection, &request).await?;
                    }
                    Ok::<_, io::Error>(())
                };
                tasks.push(task);
            }

            while let Some(res) = tasks.next().await {
                res?;
            }

            Ok(Uploaded::from_raw(
                tl::types::InputFileBig {
                    id: file_id,
                    parts: total_parts,
                    name,
                }
                .into(),
            ))
        } else {
            let connection = self.next_upload_connection();
            let mut md5 = md5::Context::new();
            while let Some((part, bytes)) = parts.next_part().await? {
                md5.consume(&bytes);
                let request = tl::functions::upload::SaveFilePart {
                    file_id,
                    file_part: part,
                    bytes,
                };
                self.upload_part(connection, &request).await?;
            }
            Ok(Uploaded::from_raw(
                tl::types::InputFile {
                    id: file_id,
                    parts: total_parts,
                    name,
                    md5_checksum: format!("{:x}", md5.finalize()),
                }
                .into(),
            ))
        }
    }

    /// Uploads an async stream with progress reporting, cancellation, and `max_bytes` guardrails.
    #[cfg(feature = "transfers")]
    pub async fn upload_stream_with_options<S: AsyncRead + Unpin>(
        &self,
        stream: &mut S,
        size: usize,
        name: String,
        options: UploadOptions,
    ) -> Result<Uploaded, io::Error> {
        if let Some(max_bytes) = options.max_bytes
            && size as u64 > max_bytes
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("upload size {size} exceeds max_bytes guardrail ({max_bytes})"),
            ));
        }
        if options
            .cancel
            .as_ref()
            .is_some_and(TransferCancel::is_cancelled)
        {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "upload cancelled",
            ));
        }

        let file_id = generate_random_id();
        let name = if name.is_empty() {
            "a".to_string()
        } else {
            name
        };

        let big_file = size > BIG_FILE_SIZE;
        let parts = PartStream::new(stream, size)?;
        let total_parts = parts.total_parts();
        let uploaded_bytes = Arc::new(AtomicU64::new(0));
        let total_u64 = size as u64;

        if big_file {
            let parts = Arc::new(parts);
            let mut tasks = FuturesUnordered::new();
            for _ in 0..worker_count(self.0.configuration.upload_connections) {
                let handle = self.clone();
                let connection = self.next_upload_connection();
                let parts = Arc::clone(&parts);
                let cancel = options.cancel.clone();
                let progress = options.on_progress.clone();
                let uploaded_bytes = Arc::clone(&uploaded_bytes);
                let task = async move {
                    while let Some((part, bytes)) = parts.next_part().await? {
                        if cancel.as_ref().is_some_and(TransferCancel::is_cancelled) {
                            return Err(io::Error::new(
                                io::ErrorKind::Interrupted,
                                "upload cancelled",
                            ));
                        }
                        let chunk_len = bytes.len() as u64;
                        let request = tl::functions::upload::SaveBigFilePart {
                            file_id,
                            file_part: part,
                            file_total_parts: total_parts,
                            bytes,
                        };
                        handle.upload_part(connection, &request).await?;
                        let done =
                            uploaded_bytes.fetch_add(chunk_len, Ordering::AcqRel) + chunk_len;
                        if let Some(cb) = &progress {
                            cb(TransferProgress {
                                transferred_bytes: done,
                                total_bytes: Some(total_u64),
                            });
                        }
                    }
                    Ok(())
                };
                tasks.push(task);
            }

            while let Some(res) = tasks.next().await {
                res?;
            }

            Ok(Uploaded::from_raw(
                tl::types::InputFileBig {
                    id: file_id,
                    parts: total_parts,
                    name,
                }
                .into(),
            ))
        } else {
            let connection = self.next_upload_connection();
            let mut md5 = md5::Context::new();
            while let Some((part, bytes)) = parts.next_part().await? {
                if options
                    .cancel
                    .as_ref()
                    .is_some_and(TransferCancel::is_cancelled)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "upload cancelled",
                    ));
                }
                let chunk_len = bytes.len() as u64;
                md5.consume(&bytes);
                let request = tl::functions::upload::SaveFilePart {
                    file_id,
                    file_part: part,
                    bytes,
                };
                self.upload_part(connection, &request).await?;
                let done = uploaded_bytes.fetch_add(chunk_len, Ordering::AcqRel) + chunk_len;
                if let Some(cb) = &options.on_progress {
                    cb(TransferProgress {
                        transferred_bytes: done,
                        total_bytes: Some(total_u64),
                    });
                }
            }
            Ok(Uploaded::from_raw(
                tl::types::InputFile {
                    id: file_id,
                    parts: total_parts,
                    name,
                    md5_checksum: format!("{:x}", md5.finalize()),
                }
                .into(),
            ))
        }
    }

    /// Uploads a local file with progress reporting, cancellation, and `max_bytes` guardrails.
    #[cfg(all(feature = "fs", feature = "transfers"))]
    pub async fn upload_file_with_options<P: AsRef<Path>>(
        &self,
        path: P,
        options: UploadOptions,
    ) -> Result<Uploaded, io::Error> {
        let path = path.as_ref();
        let mut file = fs::File::open(path).await?;
        let size = file.seek(SeekFrom::End(0)).await? as usize;
        file.seek(SeekFrom::Start(0)).await?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.upload_stream_with_options(&mut file, size, name, options)
            .await
    }

    /// Uploads a local file to Telegram servers.
    ///
    /// The file is not sent to any peer, but can be used as media when sending messages for a
    /// certain period of time (less than a day). You can use this uploaded file multiple times.
    ///
    /// Refer to [`InputMessage`] to learn more uses for `uploaded_file`.
    ///
    /// If you need more control over the uploaded data, such as performing only a partial upload
    /// or with a different name, use [`Client::upload_stream`] instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(peer: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::message::InputMessage;
    ///
    /// let uploaded_file = client.upload_file("/home/username/photos/holidays.jpg").await?;
    ///
    /// client.send_message(peer, InputMessage::new().text("Check this out!").photo(uploaded_file)).await?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// [`InputMessage`]: crate::message::InputMessage
    #[cfg(feature = "fs")]
    pub async fn upload_file<P: AsRef<Path>>(&self, path: P) -> Result<Uploaded, io::Error> {
        let path = path.as_ref();

        let mut file = fs::File::open(path).await?;
        let size = file.seek(SeekFrom::End(0)).await? as usize;
        file.seek(SeekFrom::Start(0)).await?;

        // Some paths, such as `..`, don't have a name. They can't be uploaded, but opening them
        // may still work.
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        self.upload_stream(&mut file, size, name).await
    }
}

struct PartStreamInner<'a, S: AsyncRead + Unpin> {
    stream: &'a mut S,
    current_part: i32,
}

struct PartStream<'a, S: AsyncRead + Unpin> {
    inner: AsyncMutex<PartStreamInner<'a, S>>,
    size: usize,
    total_parts: i32,
}

impl<'a, S: AsyncRead + Unpin> PartStream<'a, S> {
    fn new(stream: &'a mut S, size: usize) -> Result<Self, io::Error> {
        if size == 0 {
            // Telegram doesn't have empty files, but the error would only come when using it.
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty files can't be uploaded",
            ));
        }
        // Telegram's own limit is much lower, but it depends on the account. This one also catches
        // directories, which may have a bogus size.
        let total_parts = i32::try_from(size.div_ceil(MAX_CHUNK_SIZE as usize))
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the file is too large"))?;
        Ok(Self {
            inner: AsyncMutex::new(PartStreamInner {
                stream,
                current_part: 0,
            }),
            size,
            total_parts,
        })
    }

    fn total_parts(&self) -> i32 {
        self.total_parts
    }

    async fn next_part(&self) -> Result<Option<(i32, Vec<u8>)>, io::Error> {
        let mut lock = self.inner.lock().await;
        let part = lock.current_part;
        if part >= self.total_parts {
            return Ok(None);
        }
        // Not more than the size, as the stream may have other data after the file.
        let offset = part as usize * MAX_CHUNK_SIZE as usize;
        let mut bytes = vec![0; (self.size - offset).min(MAX_CHUNK_SIZE as usize)];
        lock.stream.read_exact(&mut bytes).await?;
        lock.current_part += 1;
        Ok(Some((part, bytes)))
    }
}

#[cfg(test)]
mod tests;
