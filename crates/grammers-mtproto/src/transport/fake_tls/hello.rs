// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
//! The first message of each side.

use std::ops::Range;

use grammers_crypto::fake_tls::{
    generate_ml_kem_768_key, generate_x25519_key, hmac_sha256, is_hmac_sha256,
};

use super::{CHANGE_CIPHER_SPEC, DATA_HEADER};

/// The longest domain that a secret can have.
pub const MAX_DOMAIN_LEN: usize = 182;

/// Where the random bytes are in the first message of each side.
const RANDOM: Range<usize> = 11..43;

const HANDSHAKE_HEADER: [u8; 3] = [0x16, 0x03, 0x03];

/// The first message of the client.
pub struct ClientHello(Vec<u8>);

impl ClientHello {
    /// Creates a message like the ones of Chrome, as TDLib does.
    ///
    /// The proxy knows the secret, and compares the time with its own. Only the first
    /// [`MAX_DOMAIN_LEN`] bytes of the domain are used.
    pub fn new(domain: &[u8], secret: &[u8; 16], unix_time: u32) -> Self {
        let mut hello = vec![0x16, 0x03, 0x01];
        push_with_len(&mut hello, |hello| {
            // Its length has 3 bytes.
            hello.extend([0x01, 0x00]);
            push_with_len(hello, |hello| {
                push_body(hello, &domain[..domain.len().min(MAX_DOMAIN_LEN)]);
            });
        });

        let mut random = hmac_sha256(secret, &[&hello]);
        for (byte, time) in random[28..].iter_mut().zip(unix_time.to_le_bytes()) {
            *byte ^= time;
        }
        hello[RANDOM].copy_from_slice(&random);
        Self(hello)
    }

    /// What to send.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Whether the whole answer comes from someone who knows the secret and got this message.
    #[must_use]
    pub fn is_answered_by(&self, answer: &[u8], secret: &[u8; 16]) -> bool {
        let Some(random) = answer.get(RANDOM).and_then(|bytes| bytes.try_into().ok()) else {
            return false;
        };
        let parts = [
            &self.0[RANDOM],
            &answer[..RANDOM.start],
            &[0; 32],
            &answer[RANDOM.end..],
        ];
        is_hmac_sha256(secret, &parts, random)
    }

    /// The size of the answer, at least, according to its first bytes. That's all of it if there
    /// are as many.
    ///
    /// It returns `None` if it's not an answer.
    pub fn answer_len(answer: &[u8]) -> Option<usize> {
        let mut encrypted_header = CHANGE_CIPHER_SPEC.to_vec();
        encrypted_header.extend(DATA_HEADER);

        let mut len = 0;
        for header in [&HANDSHAKE_HEADER[..], &encrypted_header] {
            let start = len;
            len += header.len() + 2;
            let Some(bytes) = answer.get(start..len) else {
                break;
            };
            let record_len = bytes.strip_prefix(header)?;
            len += usize::from(u16::from_be_bytes(record_len.try_into().ok()?));
        }
        Some(len)
    }
}

/// Adds the length of what `push` adds, before it.
fn push_with_len(bytes: &mut Vec<u8>, push: impl FnOnce(&mut Vec<u8>)) {
    let start = bytes.len();
    bytes.extend([0; 2]);
    push(bytes);
    let len = (bytes.len() - start - 2) as u16;
    bytes[start..start + 2].copy_from_slice(&len.to_be_bytes());
}

fn push_body(hello: &mut Vec<u8>, domain: &[u8]) {
    let grease = generate_grease();

    hello.extend([0x03, 0x03]);
    hello.extend([0; 32]);
    hello.push(32);
    hello.extend(random_bytes::<32>());

    push_with_len(hello, |ciphers| {
        ciphers.extend(grease[0]);
        ciphers.extend(
            b"\x13\x01\x13\x02\x13\x03\xc0\x2b\xc0\x2f\xc0\x2c\xc0\x30\xcc\xa9\xcc\xa8\xc0\x13\
              \xc0\x14\x00\x9c\x00\x9d\x00\x2f\x00\x35",
        );
    });
    hello.extend([0x01, 0x00]);

    push_with_len(hello, |all| {
        all.extend(grease[2]);
        all.extend([0; 2]);
        for extension in shuffled(extensions(domain, &grease)) {
            all.extend(extension);
        }
        all.extend(grease[3]);
        all.extend([0x00, 0x01, 0x00]);
    });
}

/// The ones of Chrome, which sends them in any order.
fn extensions(domain: &[u8], grease: &[[u8; 2]; 7]) -> Vec<Vec<u8>> {
    let known: [&[u8]; 11] = [
        // status_request
        b"\x00\x05\x00\x05\x01\x00\x00\x00\x00",
        // ec_point_formats
        b"\x00\x0b\x00\x02\x01\x00",
        // signature_algorithms
        b"\x00\x0d\x00\x18\x00\x16\x09\x04\x09\x05\x09\x06\x04\x03\x08\x04\x04\x01\x05\x03\x08\x05\
          \x05\x01\x08\x06\x06\x01",
        // application_layer_protocol_negotiation
        b"\x00\x10\x00\x0e\x00\x0c\x02h2\x08http/1.1",
        // signed_certificate_timestamp
        b"\x00\x12\x00\x00",
        // extended_master_secret
        b"\x00\x17\x00\x00",
        // compress_certificate
        b"\x00\x1b\x00\x03\x02\x00\x02",
        // session_ticket
        b"\x00\x23\x00\x00",
        // psk_key_exchange_modes
        b"\x00\x2d\x00\x02\x01\x01",
        // application_settings
        b"\x44\xcd\x00\x05\x00\x03\x02h2",
        // renegotiation_info
        b"\xff\x01\x00\x01\x00",
    ];
    let mut extensions: Vec<_> = known.into_iter().map(<[u8]>::to_vec).collect();
    let mut add = |id: [u8; 2], push: &dyn Fn(&mut Vec<u8>)| {
        let mut extension = id.to_vec();
        push_with_len(&mut extension, push);
        extensions.push(extension);
    };

    // server_name
    add([0x00, 0x00], &|names| {
        push_with_len(names, |name| {
            name.push(0);
            push_with_len(name, |name| name.extend(domain));
        });
    });
    // supported_groups
    add([0x00, 0x0a], &|groups| {
        push_with_len(groups, |groups| {
            groups.extend(grease[4]);
            groups.extend(b"\x11\xec\x00\x1d\x00\x17\x00\x18");
        });
    });
    // supported_versions
    add([0x00, 0x2b], &|versions| {
        versions.push(6);
        versions.extend(grease[6]);
        versions.extend(b"\x03\x04\x03\x03");
    });
    // key_share, with the one of X25519MLKEM768 and the one of X25519
    add([0x00, 0x33], &|keys| {
        push_with_len(keys, |keys| {
            keys.extend(grease[4]);
            keys.extend([0x00, 0x01, 0x00]);
            keys.extend([0x11, 0xec]);
            push_with_len(keys, |key| {
                key.extend(generate_ml_kem_768_key());
                key.extend(generate_x25519_key());
            });
            keys.extend([0x00, 0x1d]);
            push_with_len(keys, |key| key.extend(generate_x25519_key()));
        });
    });
    // encrypted_client_hello
    add([0xfe, 0x0d], &|encrypted| {
        encrypted.extend(b"\x00\x00\x01\x00\x01");
        encrypted.extend(random_bytes::<1>());
        push_with_len(encrypted, |key| key.extend(generate_x25519_key()));
        push_with_len(encrypted, |payload| {
            payload.extend(&random_bytes::<240>()[..144 + 32 * random_below(4)]);
        });
    });
    extensions
}

/// The values that browsers send so that servers have to ignore unknown ones ([RFC 8701]).
///
/// The ones with consecutive indexes are different, as there can't be 2 extensions of a kind.
///
/// [RFC 8701]: https://www.rfc-editor.org/rfc/rfc8701
fn generate_grease() -> [[u8; 2]; 7] {
    let mut grease = random_bytes::<7>().map(|byte| byte & 0xf0 | 0x0a);
    for i in (1..grease.len()).step_by(2) {
        if grease[i] == grease[i - 1] {
            grease[i] ^= 0x10;
        }
    }
    grease.map(|byte| [byte; 2])
}

fn shuffled<T>(mut items: Vec<T>) -> Vec<T> {
    for i in (1..items.len()).rev() {
        items.swap(i, random_below(i + 1));
    }
    items
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("failed to generate random bytes");
    bytes
}

/// A random number, for limits that are a lot lower than the ones of its type.
fn random_below(limit: usize) -> usize {
    u32::from_le_bytes(random_bytes()) as usize % limit
}
