// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
//! The messages to imitate a connection to a website with TLS 1.3.
//!
//! The MTProto proxies whose secrets start with `ee` need them. The client's first message looks
//! like the one of a browser that goes to the domain in the secret, and only who knows the secret
//! can tell that its random bytes are a hash. After an answer to it, everything is in records of
//! encrypted data, which here have any other transport.

mod hello;

pub use hello::{ClientHello, MAX_DOMAIN_LEN};

/// The size of what's before the data in each record.
pub const RECORD_HEADER_LEN: usize = 5;

/// The most data that is sent in each record.
const MAX_RECORD_DATA_LEN: usize = 2878;

/// The record that a browser sends before the first one with encrypted data.
const CHANGE_CIPHER_SPEC: [u8; 6] = [0x14, 0x03, 0x03, 0x00, 0x01, 0x01];

/// What's at the beginning of a record with encrypted data.
const DATA_HEADER: [u8; 3] = [0x17, 0x03, 0x03];

/// Puts data in records, after what comes before the first one of the connection.
pub fn push_records(records: &mut Vec<u8>, data: &[u8], is_first: bool) {
    if is_first {
        records.extend(CHANGE_CIPHER_SPEC);
    }
    for data in data.chunks(MAX_RECORD_DATA_LEN) {
        records.extend(DATA_HEADER);
        records.extend((data.len() as u16).to_be_bytes());
        records.extend(data);
    }
}

/// How much data is after the header of a record, unless it's not of one with encrypted data.
pub fn record_data_len(header: [u8; RECORD_HEADER_LEN]) -> Option<usize> {
    let len = header.strip_prefix(&DATA_HEADER)?;
    Some(u16::from_be_bytes(len.try_into().ok()?).into())
}

#[cfg(test)]
mod tests;
