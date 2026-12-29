// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! What's known about the datacenters of the CDN, which aren't trusted like the others.
//!
//! They're run by third parties, so they have RSA keys of their own, aren't told who the user is,
//! and only answer to a few requests. Another datacenter can have the same identifier, and nothing
//! about them is saved in the session.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use grammers_mtproto::authentication::RsaKey;
use grammers_session::types::DcOption;
use grammers_tl_types::{self as tl, Serializable};

use crate::configuration::ConnectionParams;

/// After how many seconds the server forgets an authorization key.
pub(super) const KEY_EXPIRES_IN: i32 = 24 * 60 * 60;

/// For how long new connections use a key. It's less, or the server could forget it while in use.
const KEY_REUSED_FOR: Duration = Duration::from_secs(23 * 60 * 60);

#[derive(Clone, Default)]
struct CdnDc {
    address: Option<DcOption>,
    rsa_keys: Arc<[RsaKey]>,
    auth_key: Option<([u8; 256], Instant)>,
}

/// The datacenters of the CDN, by their identifier.
#[derive(Default)]
pub(super) struct CdnDcs(Mutex<HashMap<i32, CdnDc>>);

impl CdnDcs {
    /// What's needed to connect to a datacenter, or `None` if its address isn't known.
    pub(super) fn get(&self, dc_id: i32, now: Instant) -> Option<(DcOption, Arc<[RsaKey]>)> {
        let dc = self.0.lock().unwrap().get(&dc_id)?.clone();
        let mut dc_option = dc.address?;
        dc_option.auth_key = dc
            .auth_key
            .filter(|&(_, created)| now.duration_since(created) < KEY_REUSED_FOR)
            .map(|(auth_key, _)| auth_key);
        Some((dc_option, dc.rsa_keys))
    }

    pub(super) fn address(&self, dc_id: i32) -> Option<DcOption> {
        self.0.lock().unwrap().get(&dc_id)?.address.clone()
    }

    pub(super) fn set_address(&self, address: DcOption) {
        self.update(address.id, |dc| dc.address = Some(address));
    }

    pub(super) fn set_rsa_keys(&self, dc_id: i32, rsa_keys: Vec<RsaKey>) {
        self.update(dc_id, |dc| dc.rsa_keys = rsa_keys.into());
    }

    /// Remembers the key of a connection, which may have been in use already.
    pub(super) fn set_auth_key(&self, dc_id: i32, auth_key: [u8; 256], now: Instant) {
        self.update(dc_id, |dc| {
            if dc.auth_key.is_none_or(|(known, _)| known != auth_key) {
                dc.auth_key = Some((auth_key, now));
            }
        });
    }

    fn update(&self, dc_id: i32, change: impl FnOnce(&mut CdnDc)) {
        change(self.0.lock().unwrap().entry(dc_id).or_default());
    }
}

/// Adds what the first request of every connection has to say, but nothing about the device.
///
/// There's no other request to say it with, as these datacenters don't answer the usual one.
pub(super) fn with_anonymous_header(
    body: &[u8],
    api_id: i32,
    params: &ConnectionParams,
) -> Vec<u8> {
    let query = tl::functions::help::GetConfig {};
    let query_len = query.to_bytes().len();
    let mut request = tl::functions::InvokeWithLayer {
        layer: tl::LAYER,
        query: tl::functions::InitConnection {
            api_id,
            device_model: "n/a".into(),
            system_version: "n/a".into(),
            app_version: params.app_version.clone(),
            system_lang_code: params.system_lang_code.clone(),
            lang_pack: "".into(),
            lang_code: "".into(),
            proxy: None,
            params: None,
            query,
        },
    }
    .to_bytes();
    // The query is the last thing in both.
    request.truncate(request.len() - query_len);
    request.extend(body);
    request
}
