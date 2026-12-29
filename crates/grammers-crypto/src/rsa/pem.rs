// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Just enough of PEM and DER to read RSA public keys.

const INTEGER: u8 = 0x02;
const BIT_STRING: u8 = 0x03;
const SEQUENCE: u8 = 0x30;

/// The object identifier of `rsaEncryption`, with its tag and length.
const RSA_ENCRYPTION: [u8; 11] = [
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01,
];

/// The big-endian modulus and exponent.
pub(super) fn parse(pem: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let (key, has_algorithm) = if let Some(key) = contents(pem, "RSA PUBLIC KEY") {
        (decode_base64(key)?, false)
    } else {
        (decode_base64(contents(pem, "PUBLIC KEY")?)?, true)
    };

    let mut data = &key[..];
    let mut key = element(&mut data, SEQUENCE)?;
    if has_algorithm {
        if !element(&mut key, SEQUENCE)?.starts_with(&RSA_ENCRYPTION) {
            return None;
        }
        // The first byte is how many bits of the last one are not used.
        let mut bits = element(&mut key, BIT_STRING)?.strip_prefix(&[0])?;
        key = element(&mut bits, SEQUENCE)?;
    }
    let n = element(&mut key, INTEGER)?;
    let e = element(&mut key, INTEGER)?;
    Some((n.to_vec(), e.to_vec()))
}

/// What's between the lines that begin and end a block.
fn contents<'a>(pem: &'a str, label: &str) -> Option<&'a str> {
    let (_, rest) = pem.split_once(&format!("-----BEGIN {label}-----"))?;
    let (contents, _) = rest.split_once(&format!("-----END {label}-----"))?;
    Some(contents)
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// Takes the next element, which must have this tag, and returns what's in it.
fn element<'a>(data: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    let (&[got, len], mut rest) = data.split_first_chunk()?;
    if got != tag {
        return None;
    }
    let len = match len {
        0..=0x7f => usize::from(len),
        0x81 => {
            let (&[len], after) = rest.split_first_chunk()?;
            rest = after;
            usize::from(len)
        }
        0x82 => {
            let (&len, after) = rest.split_first_chunk()?;
            rest = after;
            usize::from(u16::from_be_bytes(len))
        }
        _ => return None,
    };
    let (contents, rest) = rest.split_at_checked(len)?;
    *data = rest;
    Some(contents)
}
