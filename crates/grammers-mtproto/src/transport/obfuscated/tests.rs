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
