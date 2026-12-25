// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_crypto::ObfuscatedCipher;

use super::{Error, Tagged, Transport, UnpackedOffset};
use crate::DequeBuffer;

/// Obfuscation layer for other MTProto transport protocols.
///
/// This was made by Telegram to avoid ISP blocks.
/// This is needed to connect to the Telegram servers
/// using websockets or when connecting to MTProto proxies.
///
/// This wrapper encrypts the data using AES-256-CTR with a randomly
/// generated key that is then sent at the beginning of the connection.
///
/// Obfuscated transport can only be used with "tagged" transports, which
/// provide a way to get the obfuscated tag that is used in the encryption.
///
/// See [Transport Obfuscation](https://core.telegram.org/mtproto/mtproto-transports#transport-obfuscation)
/// for more information.
pub struct Obfuscated<T: Transport + Tagged> {
    inner: T,
    head: Option<[u8; 64]>,
    decrypt_tail: usize,
    cipher: ObfuscatedCipher,
}

const FORBIDDEN_FIRST_INTS: [[u8; 4]; 7] = [
    *b"HEAD",                 // HTTP HEAD
    *b"POST",                 // HTTP POST
    *b"GET ",                 // HTTP GET
    *b"OPTI",                 // HTTP OPTIONS
    [0x16, 0x03, 0x01, 0x02], // TLS handshake
    [0xdd, 0xdd, 0xdd, 0xdd], // Padded Intermediate
    [0xee, 0xee, 0xee, 0xee], // Intermediate
];

impl<T: Transport + Tagged> Obfuscated<T> {
    fn random_init() -> [u8; 64] {
        let mut init = [0; 64];

        while init[4..8] == [0; 4] // Full
            || init[0] == 0xef // Abridged
            || FORBIDDEN_FIRST_INTS.iter().any(|start| start == &init[..4])
        {
            getrandom::fill(&mut init).unwrap();
        }

        init
    }

    fn generate_keys(
        inner: &mut T,
        secret: Option<&[u8; 16]>,
        dc_id: Option<i16>,
    ) -> ([u8; 64], ObfuscatedCipher) {
        let mut init = Self::random_init();

        init[56..60].copy_from_slice(&inner.init_tag());
        if let Some(dc) = dc_id {
            init[60..62].copy_from_slice(&dc.to_le_bytes());
        }

        let mut cipher = match secret {
            Some(secret) => ObfuscatedCipher::with_secret(&init, secret),
            None => ObfuscatedCipher::new(&init),
        };

        let mut encrypted_init = init;
        cipher.encrypt(&mut encrypted_init);
        init[56..64].copy_from_slice(&encrypted_init[56..64]);

        (init, cipher)
    }

    pub fn new(mut inner: T) -> Self {
        let (init, cipher) = Self::generate_keys(&mut inner, None, None);

        Self {
            inner,
            head: Some(init),
            decrypt_tail: 0,
            cipher,
        }
    }

    /// Creates an obfuscated transport authenticated with a 16-byte MTProto proxy `secret`
    /// and optional target `dc_id` embedded at bytes `60..62` of the 64-byte header.
    pub fn with_secret(mut inner: T, secret: &[u8; 16], dc_id: Option<i16>) -> Self {
        let (init, cipher) = Self::generate_keys(&mut inner, Some(secret), dc_id);

        Self {
            inner,
            head: Some(init),
            decrypt_tail: 0,
            cipher,
        }
    }
}

impl<T: Transport + Tagged> Transport for Obfuscated<T> {
    fn pack(&mut self, buffer: &mut DequeBuffer<u8>) {
        self.inner.pack(buffer);
        self.cipher.encrypt(buffer.as_mut());
        if let Some(head) = self.head.take() {
            buffer.extend_front(&head);
        }
    }

    fn unpack(&mut self, buffer: &mut [u8]) -> Result<UnpackedOffset, Error> {
        if buffer.len() < self.decrypt_tail {
            return Err(Error::BadLen { got: -1 });
        }

        self.cipher.decrypt(&mut buffer[self.decrypt_tail..]);
        self.decrypt_tail = buffer.len();

        match self.inner.unpack(buffer) {
            Ok(offset) => {
                self.decrypt_tail -= offset.next_offset;
                Ok(offset)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{Abridged, PaddedIntermediate};

    #[test]
    fn obfuscated_with_secret_embeds_tag_and_dc_id() {
        let secret = [0x42u8; 16];
        let mut client = Obfuscated::with_secret(Abridged::new(), &secret, Some(2));
        let mut buf = DequeBuffer::with_capacity(64, 64);
        buf.extend_back(&[0x11u8; 16]);
        client.pack(&mut buf);

        assert!(buf.len() > 64);
        let head: [u8; 64] = buf[..64].try_into().unwrap();
        let mut rev = head;
        rev.reverse();
        let mut server = ObfuscatedCipher::with_secret(&rev, &secret);
        let mut decrypted_head = head;
        server.decrypt(&mut decrypted_head);
        assert_eq!(&decrypted_head[56..60], &[0xef; 4]);
        assert_eq!(&decrypted_head[60..62], &2i16.to_le_bytes());

        let mut payload = buf[64..].to_vec();
        server.decrypt(&mut payload);
        let mut abridged = Abridged::new();
        let offset = abridged.unpack(&mut payload).unwrap();
        assert_eq!(&payload[offset.data_range], &[0x11u8; 16]);
    }

    #[test]
    fn obfuscated_padded_intermediate_round_trip() {
        let secret = [0x71u8; 16];
        let mut client = Obfuscated::with_secret(PaddedIntermediate::new(), &secret, Some(-2));
        let mut buf = DequeBuffer::with_capacity(64, 64);
        // Plain MTProto packet: auth_key_id(8=0) + msg_id(8) + len(4=8) + body(8)
        let mut plain = vec![0u8; 8];
        plain.extend_from_slice(&1i64.to_le_bytes());
        plain.extend_from_slice(&8i32.to_le_bytes());
        plain.extend_from_slice(&[0xaa; 8]);
        buf.extend_back(&plain);
        client.pack(&mut buf);

        let head: [u8; 64] = buf[..64].try_into().unwrap();
        let mut rev = head;
        rev.reverse();
        let mut server = ObfuscatedCipher::with_secret(&rev, &secret);
        let mut decrypted_head = head;
        server.decrypt(&mut decrypted_head);
        assert_eq!(&decrypted_head[56..60], &[0xdd; 4]);
        assert_eq!(&decrypted_head[60..62], &(-2i16).to_le_bytes());

        let mut payload = buf[64..].to_vec();
        server.decrypt(&mut payload);
        let mut padded = PaddedIntermediate::new();
        let offset = padded.unpack(&mut payload).unwrap();
        assert_eq!(&payload[offset.data_range], plain.as_slice());
    }
}
