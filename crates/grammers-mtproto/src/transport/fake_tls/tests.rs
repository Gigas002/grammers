// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
use std::collections::BTreeMap;

use grammers_crypto::fake_tls::hmac_sha256;

use super::*;

const SECRET: [u8; 16] = *b"0123456789abcdef";
const TIME: u32 = 1_800_000_000;

/// Reads a message as a server would, and fails if there's anything out of place.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> &'a [u8] {
        let (taken, rest) = self.0.split_at(len);
        self.0 = rest;
        taken
    }

    fn u16(&mut self) -> u16 {
        u16::from_be_bytes(self.take(2).try_into().unwrap())
    }

    fn with_len(&mut self) -> Self {
        let len = self.u16().into();
        Self(self.take(len))
    }
}

struct ParsedHello {
    ciphers: Vec<u8>,
    order: Vec<u16>,
    extensions: BTreeMap<u16, Vec<u8>>,
}

fn is_grease(id: u16) -> bool {
    let [a, b] = id.to_be_bytes();
    a == b && a & 0x0f == 0x0a
}

fn parse(hello: &[u8]) -> ParsedHello {
    let mut reader = Reader(hello);
    assert_eq!(reader.take(3), [0x16, 0x03, 0x01]);
    let mut handshake = reader.with_len();
    assert!(reader.0.is_empty());
    assert_eq!(handshake.take(2), [0x01, 0x00]);
    let mut body = handshake.with_len();
    assert!(handshake.0.is_empty());

    assert_eq!(body.take(2), [0x03, 0x03]);
    body.take(32);
    assert_eq!(body.take(1), [32]);
    body.take(32);
    let ciphers = body.with_len().0.to_vec();
    assert_eq!(body.take(2), [0x01, 0x00]);
    let mut all = body.with_len();
    assert!(body.0.is_empty());

    let mut order = Vec::new();
    let mut extensions = BTreeMap::new();
    while !all.0.is_empty() {
        let id = all.u16();
        order.push(id);
        let repeated = extensions.insert(id, all.with_len().0.to_vec());
        assert_eq!(repeated, None, "extension {id:#x} is repeated");
    }
    ParsedHello {
        ciphers,
        order,
        extensions,
    }
}

#[test]
fn hello_is_like_the_one_of_a_browser() {
    let hello = ClientHello::new(b"example.com", &SECRET, TIME);
    let parsed = parse(hello.as_bytes());

    assert_eq!(parsed.ciphers.len(), 32);
    assert!(is_grease(u16::from_be_bytes([
        parsed.ciphers[0],
        parsed.ciphers[1]
    ])));
    let [first, .., last] = parsed.order[..] else {
        panic!("no extensions");
    };
    assert!(is_grease(first) && is_grease(last));
    let ids = parsed.extensions.keys().copied();
    assert_eq!(ids.filter(|&id| !is_grease(id)).collect::<Vec<_>>(), KNOWN);
    assert_eq!(parsed.extensions[&0], b"\x00\x0e\x00\x00\x0bexample.com");

    let mut keys = Reader(&parsed.extensions[&0x33]).with_len();
    let mut groups = Reader(&parsed.extensions[&0x0a]).with_len();
    for (id, len) in [(None, 1), (Some(0x11ec), 1216), (Some(0x1d), 32)] {
        let group = keys.u16();
        assert_eq!(group, groups.u16());
        assert!(id.map_or(is_grease(group), |id| id == group));
        assert_eq!(keys.with_len().0.len(), len);
    }
    assert!(keys.0.is_empty());

    let mut encrypted = Reader(&parsed.extensions[&0xfe0d]);
    assert_eq!(encrypted.take(5), [0, 0, 1, 0, 1]);
    encrypted.take(1);
    assert_eq!(encrypted.with_len().0.len(), 32);
    assert!([144, 176, 208, 240].contains(&encrypted.with_len().0.len()));
    assert!(encrypted.0.is_empty());
}

/// The extensions of Chrome.
const KNOWN: [u16; 16] = [
    0x00, 0x05, 0x0a, 0x0b, 0x0d, 0x10, 0x12, 0x17, 0x1b, 0x23, 0x2b, 0x2d, 0x33, 0x44cd, 0xfe0d,
    0xff01,
];

#[test]
fn extensions_are_in_any_order() {
    let hellos: Vec<_> = (0..50)
        .map(|_| ClientHello::new(b"example.com", &SECRET, TIME))
        .collect();
    let mut orders: Vec<_> = hellos
        .iter()
        .map(|hello| {
            let order = parse(hello.as_bytes()).order;
            order.into_iter().filter(|&id| !is_grease(id)).collect()
        })
        .collect::<Vec<Vec<_>>>();
    orders.sort();
    orders.dedup();
    assert!(orders.len() > 45, "{} orders", orders.len());
}

#[test]
fn hello_proves_that_the_secret_is_known() {
    let hello = ClientHello::new(b"example.com", &SECRET, TIME);
    let mut bytes = hello.as_bytes().to_vec();
    let random: [u8; 32] = bytes[11..43].try_into().unwrap();
    bytes[11..43].fill(0);
    let hash = hmac_sha256(&SECRET, &[&bytes]);
    assert_eq!(random[..28], hash[..28]);
    let time = std::array::from_fn(|i| random[28 + i] ^ hash[28 + i]);
    assert_eq!(u32::from_le_bytes(time), TIME);
}

#[test]
fn long_domains_are_cut() {
    let domain = vec![b'a'; 60_000];
    let hello = ClientHello::new(&domain, &SECRET, TIME);
    let names = &parse(hello.as_bytes()).extensions[&0];
    assert_eq!(names.len(), 5 + MAX_DOMAIN_LEN);
}

/// What a proxy that knows the secret answers.
fn answer(hello: &ClientHello, encrypted: &[u8]) -> Vec<u8> {
    let mut answer = vec![
        0x16, 0x03, 0x03, 0x00, 0x7a, 0x02, 0x00, 0x00, 0x76, 0x03, 0x03,
    ];
    answer.resize(5 + 0x7a, 0);
    push_records(&mut answer, encrypted, true);
    let random = hmac_sha256(&SECRET, &[&hello.as_bytes()[11..43], &answer]);
    answer[11..43].copy_from_slice(&random);
    answer
}

#[test]
fn answers_are_checked() {
    let hello = ClientHello::new(b"example.com", &SECRET, TIME);
    let valid = answer(&hello, &[7; 1000]);
    assert!(hello.is_answered_by(&valid, &SECRET));

    assert!(!hello.is_answered_by(&valid, &[0; 16]));
    let other = ClientHello::new(b"example.com", &SECRET, TIME);
    assert!(!other.is_answered_by(&valid, &SECRET));
    for i in [0, 11, 42, 43, valid.len() - 1] {
        let mut changed = valid.clone();
        changed[i] ^= 1;
        assert!(!hello.is_answered_by(&changed, &SECRET), "byte {i}");
    }
    for len in [0, 10, 42, 43, valid.len() - 1] {
        assert!(!hello.is_answered_by(&valid[..len], &SECRET), "{len} bytes");
    }
}

#[test]
fn length_of_answers_is_known_from_their_beginning() {
    let hello = ClientHello::new(b"example.com", &SECRET, TIME);
    let valid = answer(&hello, &[7; 1000]);
    let (first, second) = (5, 5 + 0x7a + 11);
    for len in 0..=valid.len() {
        let expected = match len {
            _ if len < first => first,
            _ if len < second => second,
            _ => valid.len(),
        };
        assert_eq!(
            ClientHello::answer_len(&valid[..len]),
            Some(expected),
            "{len} bytes"
        );
    }

    // Such as an alert, or the answer of a website that isn't a proxy.
    for i in [0, 2, 5 + 0x7a, 5 + 0x7a + 8] {
        let mut changed = valid.clone();
        changed[i] ^= 1;
        assert_eq!(ClientHello::answer_len(&changed), None, "byte {i}");
    }
}

#[test]
fn data_is_sent_in_records() {
    let data: Vec<_> = (0..6000u32).map(|i| i as u8).collect();
    let mut records = Vec::new();
    push_records(&mut records, &data, true);
    let mut rest = records.strip_prefix(&[0x14, 3, 3, 0, 1, 1]).unwrap();
    let mut received: Vec<u8> = Vec::new();
    let mut lens = Vec::new();
    while let Some((header, after)) = rest.split_first_chunk() {
        let len = record_data_len(*header).unwrap();
        received.extend(&after[..len]);
        lens.push(len);
        rest = &after[len..];
    }
    assert_eq!(lens, [2878, 2878, 244]);
    assert_eq!(received, data);

    records.clear();
    push_records(&mut records, b"ab", false);
    assert_eq!(records, b"\x17\x03\x03\x00\x02ab");
    assert_eq!(record_data_len([0x15, 3, 3, 0, 2]), None);
}
