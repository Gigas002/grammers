// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Downloads from Telegram's CDN. Its servers are not trusted, so all they send is verified.

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;
use tokio::io;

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
