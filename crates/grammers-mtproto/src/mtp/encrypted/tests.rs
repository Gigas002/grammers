use super::*;

// salt + session_id
const MESSAGE_PREFIX_LEN: usize = 8 + 8;

// gzip_packed#3072cfa1 packed_data:string = Object;
const GZIP_PACKED_HEADER: [u8; 4] = [0xa1, 0xcf, 0x72, 0x30];

// msg_container#73f1f8dc messages:vector<message> = MessageContainer;
const MSG_CONTAINER_HEADER: [u8; 4] = [0xdc, 0xf8, 0xf1, 0x73];

const REQUEST: &[u8] = b"Hey!";
const REQUEST_B: &[u8] = b"Bye!";

fn auth_key() -> [u8; 256] {
    [0; 256]
}

fn ensure_buffer_is_message(buffer: &[u8], body: &[u8], seq_no: u8) {
    // buffer[0..8] is the msg_id, based on `SystemTime::now()`
    assert_ne!(&buffer[0..8], [0, 0, 0, 0, 0, 0, 0, 0]);
    // buffer[8..12] is the seq_no, ever-increasing odd number (little endian)
    assert_eq!(&buffer[8..12], [seq_no, 0, 0, 0]);
    // buffer[12..16] is the bytes, the len of the body (little endian)
    assert_eq!(&buffer[12..16], [body.len() as u8, 0, 0, 0]);
    // buffer[16..] is the body, which is padded to 4 bytes
    assert_eq!(&buffer[16..], body);
}

#[test]
fn ensure_serialization_has_salt_session_id() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build().finish(auth_key());

    mtproto.push(&mut buffer, REQUEST);
    mtproto.finalize_plain(&mut buffer);

    // salt comes first, it's zero by default.
    assert_eq!(&buffer[0..8], [0, 0, 0, 0, 0, 0, 0, 0]);

    // session_id should be random.
    assert_ne!(&buffer[8..16], [0, 0, 0, 0, 0, 0, 0, 0]);

    // Only one message should remain.
    ensure_buffer_is_message(&buffer[MESSAGE_PREFIX_LEN..], REQUEST, 1);
}

#[test]
fn ensure_correct_single_serialization() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build().finish(auth_key());

    assert!(mtproto.push(&mut buffer, REQUEST).is_some());
    mtproto.finalize_plain(&mut buffer);

    let buffer = &buffer[MESSAGE_PREFIX_LEN..];
    ensure_buffer_is_message(buffer, REQUEST, 1);
}

#[test]
fn ensure_correct_multi_serialization() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build()
        .compression_threshold(None)
        .finish(auth_key());

    assert!(mtproto.push(&mut buffer, REQUEST).is_some());
    assert!(mtproto.push(&mut buffer, REQUEST_B).is_some());
    mtproto.finalize_plain(&mut buffer);
    let buffer = &buffer[MESSAGE_PREFIX_LEN..];

    // buffer[0..8] is the msg_id for the container
    assert_ne!(&buffer[0..8], [0, 0, 0, 0, 0, 0, 0, 0]);
    // buffer[8..12] is the seq_no, maybe-increasing even number.
    // after two messages (1, 3) the next non-content related is 4.
    assert_eq!(&buffer[8..12], [4, 0, 0, 0]);
    // buffer[12..16] is the bytes, the len of the body
    assert_eq!(&buffer[12..16], [48, 0, 0, 0]);

    // buffer[16..20] is the constructor id of the container
    assert_eq!(&buffer[16..20], MSG_CONTAINER_HEADER);
    // buffer[20..24] is how many messages are included
    assert_eq!(&buffer[20..24], [2, 0, 0, 0]);

    // buffer[24..44] is an inner message
    ensure_buffer_is_message(&buffer[24..44], REQUEST, 1);

    // buffer[44..] is the other inner message
    ensure_buffer_is_message(&buffer[44..], REQUEST_B, 3);
}

#[test]
fn ensure_correct_single_large_serialization() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build()
        .compression_threshold(None)
        .finish(auth_key());
    let data = vec![0x7f; 768 * 1024];

    assert!(mtproto.push(&mut buffer, &data).is_some());
    mtproto.finalize_plain(&mut buffer);

    let buffer = &buffer[MESSAGE_PREFIX_LEN..];
    assert_eq!(buffer.len(), 16 + data.len());
}

#[test]
fn ensure_correct_multi_large_serialization() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build()
        .compression_threshold(None)
        .finish(auth_key());
    let data = vec![0x7f; 768 * 1024];

    assert!(mtproto.push(&mut buffer, &data).is_some());
    assert!(mtproto.push(&mut buffer, &data).is_none());

    // No container should be used, only the `salt` + `session_id` (16 bytes) should count.
    mtproto.finalize_plain(&mut buffer);
    let buffer = &buffer[MESSAGE_PREFIX_LEN..];
    assert_eq!(buffer.len(), 16 + data.len());
}

#[test]
#[should_panic]
fn ensure_large_payload_panics() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build().finish(auth_key());

    mtproto.push(&mut buffer, &vec![0; 2 * 1024 * 1024]);
}

#[test]
#[should_panic]
fn ensure_non_padded_payload_panics() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build().finish(auth_key());

    mtproto.push(&mut buffer, &[1, 2, 3]);
}

#[test]
fn ensure_no_compression_is_honored() {
    // A large vector of null bytes should compress
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtproto = Encrypted::build()
        .compression_threshold(None)
        .finish(auth_key());

    mtproto.push(&mut buffer, &vec![0; 512 * 1024]);
    mtproto.finalize_plain(&mut buffer);
    assert!(!buffer.as_ref().windows(4).any(|w| w == GZIP_PACKED_HEADER));
}

#[test]
fn ensure_some_compression() {
    // A large vector of null bytes should compress
    {
        // High threshold not reached, should not compress
        let mut buffer = DequeBuffer::with_capacity(0, 0);
        let mut mtproto = Encrypted::build()
            .compression_threshold(Some(768 * 1024))
            .finish(auth_key());
        mtproto.push(&mut buffer, &vec![0; 512 * 1024]);
        mtproto.finalize_plain(&mut buffer);
        assert!(!buffer.as_ref().windows(4).any(|w| w == GZIP_PACKED_HEADER));
    }
    {
        // Low threshold is exceeded, should compress
        let mut buffer = DequeBuffer::with_capacity(0, 0);
        let mut mtproto = Encrypted::build()
            .compression_threshold(Some(256 * 1024))
            .finish(auth_key());
        mtproto.push(&mut buffer, &vec![0; 512 * 1024]);
        mtproto.finalize_plain(&mut buffer);
        assert!(buffer.as_ref().windows(4).any(|w| w == GZIP_PACKED_HEADER));
    }
    {
        // The default should compress
        let mut buffer = DequeBuffer::with_capacity(0, 0);
        let mut mtproto = Encrypted::build().finish(auth_key());
        mtproto.push(&mut buffer, &vec![0; 512 * 1024]);
        mtproto.finalize_plain(&mut buffer);
        assert!(buffer.as_ref().windows(4).any(|w| w == GZIP_PACKED_HEADER));
    }
}

#[test]
fn rejects_mismatched_session_id_and_unexpected_service_frames_without_panicking() {
    let mut mtproto = Encrypted::build().finish(auth_key());
    // Direct calls to unexpected service handlers must return Err, not panic.
    assert!(matches!(
        mtproto.handle_future_salt(manual_tl::Message {
            msg_id: 1,
            seq_no: 0,
            body: Vec::new(),
        }),
        Err(DeserializeError::UnexpectedConstructor { .. })
    ));
    assert!(matches!(
        mtproto.handle_msg_copy(manual_tl::Message {
            msg_id: 1,
            seq_no: 0,
            body: Vec::new(),
        }),
        Err(DeserializeError::UnexpectedConstructor { .. })
    ));

    // Craft a server-side encrypted packet with a mismatched session_id (x = 8).
    let wrong_session_id = mtproto.session_id.wrapping_add(1);
    let mut plain = Vec::with_capacity(48);
    plain.extend_from_slice(&0i64.to_le_bytes()); // salt
    plain.extend_from_slice(&wrong_session_id.to_le_bytes());
    plain.extend_from_slice(&1i64.to_le_bytes()); // msg_id
    plain.extend_from_slice(&0i32.to_le_bytes()); // seq_no
    plain.extend_from_slice(&4i32.to_le_bytes()); // len
    plain.extend_from_slice(&[0u8; 4]); // body (36 bytes total)
    plain.extend_from_slice(&[0x33u8; 12]); // 12 bytes padding -> 48 bytes (divisible by 16)

    let key = grammers_crypto::AuthKey::from_bytes(auth_key());
    let key_bytes = key.to_bytes();
    let msg_key_large = grammers_crypto::sha256_concat(&[&key_bytes[88 + 8..88 + 8 + 32], &plain]);
    let msg_key: [u8; 16] = msg_key_large[8..24].try_into().unwrap();
    let a = grammers_crypto::sha256_concat(&[&msg_key, &key_bytes[8..8 + 36]]);
    let b = grammers_crypto::sha256_concat(&[&key_bytes[40 + 8..40 + 8 + 36], &msg_key]);
    let aes_key: [u8; 32] = std::array::from_fn(|i| if (8..24).contains(&i) { b[i] } else { a[i] });
    let aes_iv: [u8; 32] = std::array::from_fn(|i| if (8..24).contains(&i) { a[i] } else { b[i] });

    let mut ciphertext = plain;
    grammers_crypto::aes::ige_encrypt(&mut ciphertext, &aes_key, &aes_iv);
    let mut packet = Vec::with_capacity(24 + ciphertext.len());
    packet.extend_from_slice(&key.key_id());
    packet.extend_from_slice(&msg_key);
    packet.extend_from_slice(&ciphertext);

    let err = mtproto.deserialize(&mut packet).unwrap_err();
    assert_eq!(
        err,
        DeserializeError::BadSessionId {
            got: wrong_session_id,
            expected: mtproto.session_id,
        }
    );
}

// Each level was a recursive call, so a packet of a few kilobytes could overflow the stack and
// abort the process.
#[test]
fn rejects_too_many_nested_packed_objects() {
    let nested = |levels| {
        let mut body = tl::enums::Updates::TooLong.to_bytes();
        for _ in 0..levels {
            body = manual_tl::GzipPacked::new(&body).to_bytes();
        }
        let message = manual_tl::Message {
            msg_id: 1,
            seq_no: 0,
            body,
        };
        let mut mtproto = Encrypted::build().finish(auth_key());
        mtproto
            .process_message(message, 0)
            .map(|()| mtproto.deserialization.len())
    };

    assert_eq!(nested(2), Ok(1));
    assert_eq!(
        nested(100),
        Err(DeserializeError::UnexpectedConstructor {
            id: manual_tl::GzipPacked::CONSTRUCTOR_ID
        })
    );
}
