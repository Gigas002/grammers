// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Downloads from Telegram's CDN. Its servers are not trusted, so all they send is verified.

use std::collections::HashMap;
use std::mem;

use grammers_crypto::cdn::{CdnError, CdnFileHash, decrypt_and_verify_cdn_chunk};
use grammers_mtsender::{AuthenticationError, FileConnection, InvocationError, RsaKey};
use grammers_tl_types as tl;
use tokio::io;
use tracing::warn;

use crate::Client;

#[cfg(test)]
mod tests;

/// Method implementations related to the CDN.
impl Client {
    /// Fetches CDN RSA public keys from Telegram (`help.getCdnConfig`).
    pub async fn fetch_cdn_config(&self) -> Result<tl::types::CdnConfig, InvocationError> {
        let tl::enums::CdnConfig::Config(cfg) =
            self.invoke(&tl::functions::help::GetCdnConfig {}).await?;
        Ok(cfg)
    }

    /// Gives the RSA keys of the CDN to the sender pool. It's only done once, unless they're not
    /// valid anymore and it has to be done `again`.
    async fn load_cdn_keys(&self, dc_id: i32, again: bool) -> Result<(), InvocationError> {
        let mut dcs_with_keys = self.0.cdn_dcs_with_keys.lock().await;
        if !again && dcs_with_keys.contains(&dc_id) {
            return Ok(());
        }

        let mut keys = HashMap::<_, Vec<_>>::new();
        for tl::enums::CdnPublicKey::Key(key) in self.fetch_cdn_config().await?.public_keys {
            match RsaKey::from_pem(&key.public_key) {
                Some(rsa_key) => keys.entry(key.dc_id).or_default().push(rsa_key),
                None => warn!(key.dc_id, "ignoring an invalid key of the CDN"),
            }
        }
        *dcs_with_keys = keys.keys().copied().collect();
        for (dc_id, rsa_keys) in keys {
            self.0.handle.set_cdn_keys(dc_id, rsa_keys);
        }

        if dcs_with_keys.contains(&dc_id) {
            Ok(())
        } else {
            Err(InvocationError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                format!("there are no keys for the datacenter {dc_id} of the CDN"),
            )))
        }
    }

    /// Invokes a request in a datacenter of the CDN.
    async fn invoke_in_cdn<R: tl::RemoteCall>(
        &self,
        dc_id: i32,
        connection: FileConnection,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        let handle = &self.0.handle;
        self.load_cdn_keys(dc_id, false).await?;
        match handle.invoke_in_cdn(dc_id, connection, request).await {
            Err(InvocationError::Authentication(AuthenticationError::UnknownFingerprints {
                ..
            })) => self.load_cdn_keys(dc_id, true).await?,
            // The authorization key expired. The next connection generates another one.
            Err(InvocationError::Transport(_)) => {}
            result => return result,
        }
        handle.invoke_in_cdn(dc_id, connection, request).await
    }

    /// Downloads a part of a file, or returns `None` if the CDN doesn't have it anymore. Then, the
    /// datacenter where the file is has to be asked for it again.
    pub(super) async fn download_from_cdn(
        &self,
        file: &mut CdnFile,
        file_dc: i32,
        offset: i64,
        limit: i32,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        if let Some(bytes) = file.downloaded(offset, limit) {
            return Ok(Some(bytes));
        }
        match self
            .download_hashed_part(file, file_dc, offset, limit)
            .await
        {
            Ok(Some(part)) => file.part = part,
            Ok(None) => return Ok(None),
            Err(e) if e.is("FILE_TOKEN_INVALID") || e.is("REQUEST_TOKEN_INVALID") => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
        Ok(file.downloaded(offset, limit))
    }

    /// Downloads and verifies a part of the file that has the given one.
    async fn download_hashed_part(
        &self,
        file: &mut CdnFile,
        file_dc: i32,
        offset: i64,
        limit: i32,
    ) -> Result<Option<Part>, InvocationError> {
        let (offset, limit) = hashed_part(offset, limit);
        file.hashes.retain(|hash| hash.offset >= offset);

        let request = tl::functions::upload::GetCdnFile {
            file_token: file.redirect.file_token.clone(),
            offset,
            limit,
        };
        let mut uploaded = false;
        let mut bytes = loop {
            let answer = self.invoke_in_cdn(file.redirect.dc_id, file.connection, &request);
            match answer.await? {
                tl::enums::upload::CdnFile::File(cdn_file) => break cdn_file.bytes,
                tl::enums::upload::CdnFile::ReuploadNeeded(_) if uploaded => return Ok(None),
                tl::enums::upload::CdnFile::ReuploadNeeded(reupload) => {
                    let request = tl::functions::upload::ReuploadCdnFile {
                        file_token: file.redirect.file_token.clone(),
                        request_token: reupload.request_token,
                    };
                    file.add_hashes(&self.invoke_in_dc(file_dc, &request).await?)?;
                    uploaded = true;
                }
            }
        };

        let end = offset + bytes.len() as i64;
        while let Some(missing) = file.first_without_hash(offset, end) {
            let request = tl::functions::upload::GetCdnFileHashes {
                file_token: file.redirect.file_token.clone(),
                offset: missing,
            };
            file.add_hashes(&self.invoke_in_dc(file_dc, &request).await?)?;
            if file.first_without_hash(offset, end) == Some(missing) {
                return Err(invalid_data(CdnError::MissingHash { offset: missing }));
            }
        }
        // The hash of what's missing at the end can't be verified, but it shows that it exists.
        if bytes.len() < limit as usize
            && let Some(hash) = file.hashes.iter().find(|hash| hash.offset >= end)
        {
            return Err(invalid_data(CdnError::TruncatedChunk {
                offset: hash.offset,
                expected: hash.limit as usize,
                actual: 0,
            }));
        }
        decrypt_and_verify_cdn_chunk(
            &file.redirect.encryption_key,
            &file.redirect.encryption_iv,
            offset,
            &mut bytes,
            &file.hashes,
        )
        .map_err(invalid_data)?;
        Ok(Some(Part {
            offset,
            limit,
            bytes,
        }))
    }
}

/// A file that is in the CDN.
pub(super) struct CdnFile {
    redirect: tl::types::upload::FileCdnRedirect,
    connection: FileConnection,
    /// The ones known so far, in any order.
    hashes: Vec<CdnFileHash>,
    /// The last one downloaded, if it has more than what was needed.
    part: Part,
}

/// A part of a file which was verified.
#[derive(Default)]
struct Part {
    offset: i64,
    limit: i32,
    /// There are less than the limit at the end of the file.
    bytes: Vec<u8>,
}

impl CdnFile {
    pub(super) fn new(
        mut redirect: tl::types::upload::FileCdnRedirect,
        connection: FileConnection,
    ) -> Result<Self, InvocationError> {
        let hashes = mem::take(&mut redirect.file_hashes);
        let mut file = Self {
            redirect,
            connection,
            hashes: Vec::new(),
            part: Part::default(),
        };
        file.add_hashes(&hashes)?;
        Ok(file)
    }

    fn add_hashes(&mut self, hashes: &[tl::enums::FileHash]) -> Result<(), InvocationError> {
        for tl::enums::FileHash::Hash(hash) in hashes {
            if self.hashes.iter().any(|known| known.offset == hash.offset) {
                continue;
            }
            let bytes = hash.hash.as_slice();
            self.hashes.push(CdnFileHash {
                offset: hash.offset,
                limit: hash.limit,
                hash: bytes
                    .try_into()
                    .map_err(|_| invalid_data(CdnError::InvalidHashLength(bytes.len())))?,
            });
        }
        Ok(())
    }

    /// Where the hashes that are known end, unless they cover all the range.
    fn first_without_hash(&self, start: i64, end: i64) -> Option<i64> {
        let mut offset = start;
        while offset < end {
            let covers = |hash: &&CdnFileHash| hash.offset == offset && hash.limit > 0;
            match self.hashes.iter().find(covers) {
                Some(hash) => offset += i64::from(hash.limit),
                None => return Some(offset),
            }
        }
        None
    }

    /// What's in the last part, if it has all of the given one.
    fn downloaded(&mut self, offset: i64, limit: i32) -> Option<Vec<u8>> {
        let Part {
            offset: part_offset,
            limit: part_limit,
            ref bytes,
        } = self.part;
        let skipped = offset - part_offset;
        if skipped < 0 || skipped + i64::from(limit) > i64::from(part_limit) {
            return None;
        }
        if limit == part_limit {
            return Some(mem::take(&mut self.part).bytes);
        }
        let start = (skipped as usize).min(bytes.len());
        let end = (skipped as usize + limit as usize).min(bytes.len());
        Some(bytes[start..end].to_vec())
    }
}

/// The part of a file to ask for, which has the given one.
///
/// The limit must be a divisor of 1 MiB, and all that a hash is for is needed to verify it.
fn hashed_part(offset: i64, limit: i32) -> (i64, i32) {
    /// Their size is not documented, but other clients depend on it too.
    const HASHED_SIZE: i64 = 128 * 1024;

    let last = offset + i64::from(limit) - 1;
    let mut size = HASHED_SIZE;
    // Requests don't cross a multiple of 1 MiB, so it's never larger.
    while offset / size != last / size {
        size *= 2;
    }
    (offset - offset % size, size as i32)
}

fn invalid_data(error: CdnError) -> InvocationError {
    InvocationError::Io(io::Error::new(io::ErrorKind::InvalidData, error))
}
