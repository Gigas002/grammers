// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

#[cfg(feature = "transfers")]
use std::future::Future;
use std::mem;
#[cfg(feature = "transfers")]
use std::pin::Pin;
use std::sync::Arc;
#[cfg(feature = "transfers")]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(feature = "fs")]
use std::{io::SeekFrom, path::Path};

use futures_util::stream::{FuturesUnordered, StreamExt as _};
use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;
use tokio::io::{self, AsyncRead, AsyncReadExt};
use tokio::sync::Mutex as AsyncMutex;
#[cfg(feature = "fs")]
use tokio::{
    fs,
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::mpsc::unbounded_channel,
};

use super::Client;
use crate::media::{Downloadable, Uploaded};
use crate::utils::generate_random_id;

pub const MIN_CHUNK_SIZE: i32 = 4 * 1024;
pub const MAX_CHUNK_SIZE: i32 = 512 * 1024;
const FILE_MIGRATE_ERROR: i32 = 303;
const BIG_FILE_SIZE: usize = 10 * 1024 * 1024;
const WORKER_COUNT: usize = 4;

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

fn extract_file_bytes(file: tl::enums::upload::File) -> Result<Vec<u8>, InvocationError> {
    match file {
        tl::enums::upload::File::File(f) => Ok(f.bytes),
        tl::enums::upload::File::CdnRedirect(_) => Err(InvocationError::Io(io::Error::new(
            io::ErrorKind::Unsupported,
            "CDN redirect is not supported when cdn_supported = false",
        ))),
    }
}

#[cfg(feature = "cdn")]
fn tl_file_hashes_to_cdn(
    hashes: &[tl::enums::FileHash],
) -> Result<Vec<grammers_crypto::cdn::CdnFileHash>, InvocationError> {
    hashes
        .iter()
        .map(|h| {
            let tl::enums::FileHash::Hash(h) = h;
            let hash: [u8; 32] = h.hash.as_slice().try_into().map_err(|_| {
                InvocationError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    grammers_crypto::cdn::CdnError::InvalidHashLength(h.hash.len()),
                ))
            })?;
            Ok(grammers_crypto::cdn::CdnFileHash {
                offset: h.offset,
                limit: h.limit,
                hash,
            })
        })
        .collect()
}

#[cfg(feature = "cdn")]
fn hashes_cover_range(
    offset: i64,
    len: usize,
    hashes: &[grammers_crypto::cdn::CdnFileHash],
) -> bool {
    let Some(end) = offset.checked_add(len as i64) else {
        return false;
    };
    let mut cursor = offset;
    while cursor < end {
        let Some(entry) = hashes.iter().find(|h| h.limit > 0 && h.offset == cursor) else {
            return false;
        };
        cursor += i64::from(entry.limit);
    }
    true
}

#[cfg(feature = "cdn")]
pub(crate) fn decrypt_and_verify_tl_cdn_chunk(
    redirect: &tl::types::upload::FileCdnRedirect,
    offset: i64,
    mut bytes: Vec<u8>,
    file_hashes: &[tl::enums::FileHash],
) -> Result<Vec<u8>, InvocationError> {
    let hashes = tl_file_hashes_to_cdn(file_hashes)?;
    grammers_crypto::cdn::decrypt_and_verify_cdn_chunk(
        &redirect.encryption_key,
        &redirect.encryption_iv,
        offset,
        &mut bytes,
        &hashes,
    )
    .map_err(|err| InvocationError::Io(io::Error::new(io::ErrorKind::InvalidData, err)))?;
    Ok(bytes)
}

/// Iterator returned by [`Client::iter_download`].
pub struct DownloadIter {
    client: Client,
    done: bool,
    size: Option<usize>,
    variant: DownloadIterVariant,
    dc_id: Option<i32>,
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
    Empty,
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

    /// Enables or disables SHA-256 verified CDN downloads (`upload.File::CdnRedirect`).
    /// Requires the opt-in `cdn` Cargo feature. Defaults to `false`.
    #[cfg(feature = "cdn")]
    pub fn cdn_supported(mut self, enabled: bool) -> Self {
        if let DownloadIterVariant::Request(request) = &mut self.variant {
            request.cdn_supported = enabled;
        }
        self
    }

    /// Starts downloading from `offset` bytes (must be non-negative and divisible by [`MIN_CHUNK_SIZE`]).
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
    /// Underlying MTProto requests are aligned to [`MIN_CHUNK_SIZE`] boundaries with `precise = true`,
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

    /// Fetch and return the next chunk.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, InvocationError> {
        if self.done {
            return Ok(None);
        }
        #[cfg(feature = "transfers")]
        self.check_cancel()?;

        let variant = mem::replace(&mut self.variant, DownloadIterVariant::Empty);

        let mut request = match variant {
            DownloadIterVariant::Request(r) => r,
            DownloadIterVariant::PreDownloaded(data) => {
                self.done = true;
                #[cfg(feature = "transfers")]
                {
                    return self.apply_range_and_limits(0, data);
                }
                #[cfg(not(feature = "transfers"))]
                return Ok(Some(data));
            }
            DownloadIterVariant::PreFailed(error) => {
                return Err(InvocationError::Io(error));
            }
            DownloadIterVariant::Empty => return Ok(None),
        };

        let mut dc = self
            .dc_id
            .map_or_else(|| self.client.0.session.home_dc_id(), Ok)?;
        #[cfg(feature = "transfers")]
        let mut refreshed_file_ref = false;

        loop {
            #[cfg(feature = "transfers")]
            self.check_cancel()?;

            break match self.client.invoke_in_dc(dc, &request).await {
                Ok(file) => {
                    let bytes_res = match file {
                        #[cfg(feature = "cdn")]
                        tl::enums::upload::File::CdnRedirect(redirect) if request.cdn_supported => {
                            self.client
                                .download_cdn_chunk(dc, &redirect, request.offset, request.limit)
                                .await
                        }
                        other => extract_file_bytes(other),
                    };
                    match bytes_res {
                        Ok(bytes) => {
                            let chunk_offset = request.offset;
                            let reached_known_size = self
                                .size
                                .is_some_and(|size| request.offset as usize + bytes.len() >= size);

                            if reached_known_size || bytes.len() < request.limit as usize {
                                self.done = true;
                                if bytes.is_empty() {
                                    break Ok(None);
                                }
                            }

                            request.offset += request.limit as i64;
                            self.variant = DownloadIterVariant::Request(request);

                            #[cfg(feature = "transfers")]
                            {
                                self.apply_range_and_limits(chunk_offset, bytes)
                            }
                            #[cfg(not(feature = "transfers"))]
                            {
                                let _ = chunk_offset;
                                Ok(Some(bytes))
                            }
                        }
                        Err(e) => Err(e),
                    }
                }
                Err(InvocationError::Rpc(err)) if &err.name == "AUTH_KEY_UNREGISTERED" => {
                    match self.client.copy_auth_to_dc(dc).await {
                        Ok(_) => continue,
                        Err(e) => Err(e),
                    }
                }
                Err(InvocationError::Rpc(err)) if err.code == FILE_MIGRATE_ERROR => {
                    dc = err.value.unwrap() as _;
                    continue;
                }
                #[cfg(feature = "transfers")]
                Err(InvocationError::Rpc(err))
                    if is_file_reference_error(&err.name) && !refreshed_file_ref =>
                {
                    if let Some(refresher) = self.file_ref_refresher.as_ref() {
                        refreshed_file_ref = true;
                        request.location = refresher().await?;
                        continue;
                    }
                    Err(InvocationError::Rpc(err))
                }
                Err(e) => Err(e),
            };
        }
    }
}

/// Method implementations related to uploading or downloading files.
impl Client {
    /// Fetches CDN RSA public keys from Telegram (`help.getCdnConfig`).
    #[cfg(feature = "cdn")]
    pub async fn fetch_cdn_config(&self) -> Result<tl::types::CdnConfig, InvocationError> {
        let tl::enums::CdnConfig::Config(cfg) =
            self.invoke(&tl::functions::help::GetCdnConfig {}).await?;
        Ok(cfg)
    }

    #[cfg(feature = "cdn")]
    async fn download_cdn_chunk(
        &self,
        main_dc: i32,
        redirect: &tl::types::upload::FileCdnRedirect,
        offset: i64,
        limit: i32,
    ) -> Result<Vec<u8>, InvocationError> {
        let mut hashes = redirect.file_hashes.clone();
        let mut reuploaded = false;
        let bytes = loop {
            let cdn_resp = self
                .invoke_in_dc(
                    redirect.dc_id,
                    &tl::functions::upload::GetCdnFile {
                        file_token: redirect.file_token.clone(),
                        offset,
                        limit,
                    },
                )
                .await?;
            match cdn_resp {
                tl::enums::upload::CdnFile::File(file) => break file.bytes,
                tl::enums::upload::CdnFile::ReuploadNeeded(reupload) => {
                    if reuploaded {
                        return Err(InvocationError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "CDN server repeatedly requested reupload",
                        )));
                    }
                    reuploaded = true;
                    hashes = self
                        .invoke_in_dc(
                            main_dc,
                            &tl::functions::upload::ReuploadCdnFile {
                                file_token: redirect.file_token.clone(),
                                request_token: reupload.request_token,
                            },
                        )
                        .await?;
                }
            }
        };

        let parsed_hashes = tl_file_hashes_to_cdn(&hashes)?;
        if !hashes_cover_range(offset, bytes.len(), &parsed_hashes) {
            hashes = self
                .invoke_in_dc(
                    main_dc,
                    &tl::functions::upload::GetCdnFileHashes {
                        file_token: redirect.file_token.clone(),
                        offset,
                    },
                )
                .await?;
        }

        decrypt_and_verify_tl_cdn_chunk(redirect, offset, bytes, &hashes)
    }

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
    /// If `<path>.part` already exists, resumes from the largest [`MIN_CHUNK_SIZE`]-aligned offset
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
        let part_path = std::path::PathBuf::from(format!("{}.part", path.display()));
        let existing_len = match fs::metadata(&part_path).await {
            Ok(meta) => meta.len(),
            Err(_) => 0,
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
        // Concurrent downloader
        if let Some((location, size)) = downloadable
            .to_raw_input_location()
            .zip(downloadable.size())
        {
            let dc_id = downloadable
                .dc_id()
                .map_or_else(|| self.0.session.home_dc_id(), Ok)?;
            if size > BIG_FILE_SIZE {
                return self
                    .download_media_concurrent(location, size, path, WORKER_COUNT, dc_id)
                    .await;
            }
        }

        let mut download = self.iter_download(downloadable);
        Ok(Client::load(path, &mut download).await?)
    }

    #[cfg(feature = "fs")]
    async fn load<P: AsRef<Path>>(path: P, download: &mut DownloadIter) -> Result<(), io::Error> {
        let mut file = fs::File::create(path).await?;
        while let Some(chunk) = download.next().await.map_err(io::Error::other)? {
            file.write_all(&chunk).await?;
        }

        Ok(())
    }

    /// Downloads a `Document` to specified path using multiple connections
    #[cfg(feature = "fs")]
    async fn download_media_concurrent<P: AsRef<Path>>(
        &self,
        location: tl::enums::InputFileLocation,
        size: usize,
        path: P,
        workers: usize,
        dc_id: i32,
    ) -> Result<(), InvocationError> {
        // Allocate
        let mut file = fs::File::create(path).await.map_err(InvocationError::Io)?;
        file.set_len(size as u64)
            .await
            .map_err(InvocationError::Io)?;
        file.seek(SeekFrom::Start(0))
            .await
            .map_err(InvocationError::Io)?;

        // Start workers
        let (tx, mut rx) = unbounded_channel();
        let part_index = Arc::new(std::sync::atomic::AtomicI64::new(0));
        let mut tasks = vec![];
        for _ in 0..workers {
            let location = location.clone();
            let tx = tx.clone();
            let part_index = part_index.clone();
            let client = self.clone();
            let task = tokio::task::spawn(async move {
                let mut retry_offset = None;
                let mut task_dc = dc_id;
                loop {
                    // Calculate file offset
                    let offset: i64 = {
                        if let Some(offset) = retry_offset {
                            retry_offset = None;
                            offset
                        } else {
                            let i = part_index.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            MAX_CHUNK_SIZE as i64 * i
                        }
                    };
                    if offset >= size as i64 {
                        break;
                    }
                    // Fetch from telegram
                    let request = &tl::functions::upload::GetFile {
                        precise: true,
                        cdn_supported: false,
                        location: location.clone(),
                        offset,
                        limit: MAX_CHUNK_SIZE,
                    };
                    match client.invoke_in_dc(task_dc, request).await {
                        Ok(file) => {
                            let bytes = extract_file_bytes(file)?;
                            if tx.send((offset as u64, bytes)).is_err() {
                                return Ok(());
                            }
                        }
                        Err(InvocationError::Rpc(err)) if &err.name == "AUTH_KEY_UNREGISTERED" => {
                            match client.copy_auth_to_dc(task_dc).await {
                                Ok(_) => {
                                    retry_offset = Some(offset);
                                    continue;
                                }
                                Err(e) => return Err(e),
                            }
                        }
                        Err(InvocationError::Rpc(err)) => {
                            if err.code == FILE_MIGRATE_ERROR {
                                task_dc = err.value.unwrap() as _;
                                retry_offset = Some(offset);
                                continue;
                            }
                            return Err(InvocationError::Rpc(err));
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok::<(), InvocationError>(())
            });
            tasks.push(task);
        }
        drop(tx);

        // File write loop
        let mut pos = 0;
        while let Some((offset, data)) = rx.recv().await {
            if offset != pos {
                file.seek(SeekFrom::Start(offset)).await?;
            }
            file.write_all(&data).await?;
            pos = offset + data.len() as u64;
        }

        // Check if all tasks finished successfully
        for task in tasks {
            let res = task.await.map_err(io::Error::other)?;
            res?;
        }
        Ok(())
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
        let parts = PartStream::new(stream, size);
        let total_parts = parts.total_parts();

        if big_file {
            let parts = Arc::new(parts);
            let mut tasks = FuturesUnordered::new();
            for _ in 0..WORKER_COUNT {
                let handle = self.clone();
                let parts = Arc::clone(&parts);
                let task = async move {
                    while let Some((part, bytes)) = parts.next_part().await? {
                        let ok = handle
                            .invoke(&tl::functions::upload::SaveBigFilePart {
                                file_id,
                                file_part: part,
                                file_total_parts: total_parts,
                                bytes,
                            })
                            .await
                            .map_err(io::Error::other)?;

                        if !ok {
                            return Err(io::Error::other("server failed to store uploaded data"));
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
            let mut md5 = md5::Context::new();
            while let Some((part, bytes)) = parts.next_part().await? {
                md5.consume(&bytes);
                let ok = self
                    .invoke(&tl::functions::upload::SaveFilePart {
                        file_id,
                        file_part: part,
                        bytes,
                    })
                    .await
                    .map_err(io::Error::other)?;

                if !ok {
                    return Err(io::Error::other("server failed to store uploaded data"));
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
        let parts = PartStream::new(stream, size);
        let total_parts = parts.total_parts();
        let uploaded_bytes = Arc::new(AtomicU64::new(0));
        let total_u64 = size as u64;

        if big_file {
            let parts = Arc::new(parts);
            let mut tasks = FuturesUnordered::new();
            for _ in 0..WORKER_COUNT {
                let handle = self.clone();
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
                        let ok = handle
                            .invoke(&tl::functions::upload::SaveBigFilePart {
                                file_id,
                                file_part: part,
                                file_total_parts: total_parts,
                                bytes,
                            })
                            .await
                            .map_err(io::Error::other)?;
                        if !ok {
                            return Err(io::Error::other("server failed to store uploaded data"));
                        }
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
                let ok = self
                    .invoke(&tl::functions::upload::SaveFilePart {
                        file_id,
                        file_part: part,
                        bytes,
                    })
                    .await
                    .map_err(io::Error::other)?;
                if !ok {
                    return Err(io::Error::other("server failed to store uploaded data"));
                }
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
            .unwrap_or_else(|| "a".to_owned());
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

        // File name will only be `None` for `..` path, and directories cannot be uploaded as
        // files, so it's fine to unwrap.
        let name = path.file_name().unwrap().to_string_lossy().to_string();

        self.upload_stream(&mut file, size, name).await
    }
}

struct PartStreamInner<'a, S: AsyncRead + Unpin> {
    stream: &'a mut S,
    current_part: i32,
}

struct PartStream<'a, S: AsyncRead + Unpin> {
    inner: AsyncMutex<PartStreamInner<'a, S>>,
    total_parts: i32,
}

impl<'a, S: AsyncRead + Unpin> PartStream<'a, S> {
    fn new(stream: &'a mut S, size: usize) -> Self {
        let total_parts = size.div_ceil(MAX_CHUNK_SIZE as usize) as i32;
        Self {
            inner: AsyncMutex::new(PartStreamInner {
                stream,
                current_part: 0,
            }),
            total_parts,
        }
    }

    fn total_parts(&self) -> i32 {
        self.total_parts
    }

    async fn next_part(&self) -> Result<Option<(i32, Vec<u8>)>, io::Error> {
        let mut lock = self.inner.lock().await;
        if lock.current_part >= self.total_parts {
            return Ok(None);
        }
        let mut read = 0;
        let mut buffer = vec![0; MAX_CHUNK_SIZE as usize];

        while read != buffer.len() {
            let n = lock.stream.read(&mut buffer[read..]).await?;
            if n == 0 {
                if lock.current_part == self.total_parts - 1 {
                    break;
                } else {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "reached EOF before reaching the last file part",
                    ));
                }
            }
            read += n;
        }

        let bytes = if read == buffer.len() {
            buffer
        } else {
            buffer[..read].to_vec()
        };

        let res = Ok(Some((lock.current_part, bytes)));
        lock.current_part += 1;
        res
    }
}

#[cfg(test)]
mod tests;
