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
