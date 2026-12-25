// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Contains the function to RSA-encrypt hashed data as expected by Telegram.
//!
//! Not intended as a general implementation of RSA.

use crypto_bigint::modular::{FixedMontyForm, FixedMontyParams};
use crypto_bigint::{Odd, U2048};
use zeroize::Zeroizing;

use crate::{aes, sha256};

/// RSA public key (2048-bit odd modulus with precomputed Montgomery parameters).
pub struct Key {
    n: Odd<U2048>,
    params: FixedMontyParams<{ U2048::LIMBS }>,
    e: U2048,
}

impl Key {
    /// Parses a decimal `(n, e)` RSA public key pair into constant-time Montgomery form.
    pub fn new(n: &str, e: &str) -> Option<Self> {
        let n = U2048::from_str_radix_vartime(n, 10).ok()?;
        let odd_n = Odd::new(n).into_option()?;
        let e = U2048::from_str_radix_vartime(e, 10).ok()?;
        let params = FixedMontyParams::new(odd_n);
        Some(Self {
            n: odd_n,
            params,
            e,
        })
    }
}

/// Increment data by 1 when interpreted as a big-endian big int.
fn increment(data: &mut [u8]) {
    let mut i = data.len() - 1;
    loop {
        let (n, overflow) = data[i].overflowing_add(1);
        data[i] = n;
        if overflow {
            if let Some(ni) = i.checked_sub(1) {
                i = ni
            } else {
                i = data.len() - 1;
            }
        } else {
            break;
        }
    }
}

/// Encrypt the given data, prefixing it with a hash before, using RSA.
pub fn encrypt_hashed(data: &[u8], key: &Key, random_bytes: &[u8; 224]) -> Vec<u8> {
    // https://core.telegram.org/mtproto/auth_key#41-rsa-paddata-server-public-key-mentioned-above-is-implemented-as-follows

    // data_with_padding := data + random_padding_bytes; (precisely 192 bytes, data <= 144 bytes)
    assert!(data.len() <= 144);
    let mut data_with_padding = Zeroizing::new([0u8; 192]);
    data_with_padding[..data.len()].copy_from_slice(data);
    data_with_padding[data.len()..].copy_from_slice(&random_bytes[..192 - data.len()]);

    // data_pad_reversed := BYTE_REVERSE(data_with_padding)
    let mut data_pad_reversed = Zeroizing::new(*data_with_padding);
    data_pad_reversed.reverse();

    // a random 32-byte temp_key is generated.
    let mut temp_key = Zeroizing::new([0u8; 32]);
    temp_key.copy_from_slice(&random_bytes[192..192 + 32]);

    let key_aes_encrypted = loop {
        // data_with_hash := data_pad_reversed + SHA256(temp_key + data_with_padding)
        let mut data_with_hash = Zeroizing::new([0u8; 224]);
        data_with_hash[..192].copy_from_slice(&*data_pad_reversed);
        data_with_hash[192..].copy_from_slice(&sha256!(&*temp_key, &*data_with_padding));

        // aes_encrypted := AES256_IGE(data_with_hash, temp_key, 0)
        // Protocol requirement (MTProto 2.0 RSA_PAD §4.1): IV is fixed to 32 zero bytes;
        // confidentiality relies on the fresh random 256-bit one-time `temp_key`.
        let zero_iv = [0u8; 32];
        aes::ige_encrypt(&mut *data_with_hash, &temp_key, &zero_iv);

        // temp_key_xor := temp_key XOR SHA256(aes_encrypted)
        let mut temp_key_xor = Zeroizing::new(*temp_key);
        temp_key_xor
            .iter_mut()
            .zip(sha256!(&*data_with_hash))
            .for_each(|(a, b)| *a ^= b);

        // key_aes_encrypted := temp_key_xor + aes_encrypted (256 bytes)
        let mut candidate = Zeroizing::new([0u8; 256]);
        candidate[..32].copy_from_slice(&*temp_key_xor);
        candidate[32..].copy_from_slice(&*data_with_hash);

        // Compare as big-endian 2048-bit unsigned integer against RSA modulus n.
        let payload = U2048::from_be_slice(&*candidate);
        if payload >= key.n.get() {
            increment(&mut *temp_key);
            continue;
        }

        break payload;
    };

    // encrypted_data := RSA(key_aes_encrypted, server_pubkey) in constant time.
    let encrypted = FixedMontyForm::new(&key_aes_encrypted, &key.params)
        .pow(&key.e)
        .retrieve();
    encrypted.to_be_bytes().to_vec()
}

#[cfg(test)]
mod tests;
