// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use aes::cipher::{KeyIvInit, StreamCipher};
use zeroize::Zeroizing;

// Both directions encrypt the counter; neither needs an AES decryption schedule.
type AesCtr = ctr::Ctr128BE<aes::Aes256Enc>;

/// This implements the AES-256-CTR cipher used by Telegram to encrypt data
/// when using the obfuscated transport and MTProxy.
///
/// It is not intended to be used directly.
pub struct ObfuscatedCipher {
    rx: AesCtr,
    tx: AesCtr,
}

impl ObfuscatedCipher {
    /// Creates an obfuscated transport cipher pair from a 64-byte init payload.
    pub fn new(init: &[u8; 64]) -> Self {
        let mut init_rev = Zeroizing::new(*init);
        init_rev.reverse();
        Self {
            rx: AesCtr::new(
                init_rev[8..40].try_into().unwrap(),
                init_rev[40..56].try_into().unwrap(),
            ),
            tx: AesCtr::new(
                init[8..40].try_into().unwrap(),
                init[40..56].try_into().unwrap(),
            ),
        }
    }

    /// Creates secret-mixed AES-256-CTR streams for an MTProto proxy (`secret` is the 16-byte key).
    pub fn with_secret(init: &[u8; 64], secret: &[u8; 16]) -> Self {
        let mut init_rev = Zeroizing::new(*init);
        init_rev.reverse();
        let rx_key = Zeroizing::new(crate::sha256!(&init_rev[8..40], secret));
        let tx_key = Zeroizing::new(crate::sha256!(&init[8..40], secret));
        Self {
            rx: AesCtr::new((&*rx_key).into(), init_rev[40..56].try_into().unwrap()),
            tx: AesCtr::new((&*tx_key).into(), init[40..56].try_into().unwrap()),
        }
    }

    /// Encrypts outgoing transport bytes in place.
    pub fn encrypt(&mut self, buffer: &mut [u8]) {
        self.tx.apply_keystream(buffer);
    }

    /// Decrypts incoming transport bytes in place.
    pub fn decrypt(&mut self, buffer: &mut [u8]) {
        self.rx.apply_keystream(buffer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtproxy_secret_mixing_matches_known_vectors() {
        let nonce = std::array::from_fn(|i| i as u8);
        let mut cipher = ObfuscatedCipher::with_secret(&nonce, &[0x71; 16]);
        let mut tx: Vec<u8> = (0..64).collect();
        cipher.encrypt(&mut tx[..13]);
        cipher.encrypt(&mut tx[13..]);
        assert_eq!(
            crate::hex::to_hex(&tx),
            "2b3dd2b9d658036114772ec925cbd516f18966547015f5fb19ce0525e8a2fc705791564bef7334e509a8060a386dbd97f49e85e0e48cf6122e4588325c7c34b1"
        );
        let mut rx: Vec<u8> = (0..64).collect();
        cipher.decrypt(&mut rx[..17]);
        cipher.decrypt(&mut rx[17..]);
        assert_eq!(
            crate::hex::to_hex(&rx),
            "dbbc2ec198284166905f24f4c6cf0e836feb8f189c27ac57a73fd1bed5ebe0473f697ba0dd7dd8c675f5c8e7e8b6dd257ecbd239b477c36b05d220d2b1a05d59"
        );
    }
}
