// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Downloads from Telegram's CDN. Its servers are not trusted, so all they send is verified.

use std::collections::HashMap;

use grammers_mtsender::{AuthenticationError, InvocationError, RsaKey};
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
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        self.load_cdn_keys(dc_id, false).await?;
        match self.0.handle.invoke_in_cdn(dc_id, request).await {
            Err(InvocationError::Authentication(AuthenticationError::UnknownFingerprints {
                ..
            })) => self.load_cdn_keys(dc_id, true).await?,
            // The authorization key expired. The next connection generates another one.
            Err(InvocationError::Transport(_)) => {}
            result => return result,
        }
        self.0.handle.invoke_in_cdn(dc_id, request).await
    }

    pub(super) async fn download_cdn_chunk(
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
                .invoke_in_cdn(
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
}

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

fn decrypt_and_verify_tl_cdn_chunk(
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
