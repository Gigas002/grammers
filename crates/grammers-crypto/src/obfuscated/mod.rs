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
mod tests;
