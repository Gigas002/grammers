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

/// Encrypts a message like the server would (x = 8).
fn server_packet(session_id: i64, msg_id: i64, body: &[u8], padding: usize) -> Vec<u8> {
    let mut plain = Vec::new();
    plain.extend_from_slice(&0i64.to_le_bytes()); // salt
    plain.extend_from_slice(&session_id.to_le_bytes());
    plain.extend_from_slice(&msg_id.to_le_bytes());
    plain.extend_from_slice(&0i32.to_le_bytes()); // seq_no
    plain.extend_from_slice(&(body.len() as i32).to_le_bytes());
    plain.extend_from_slice(body);
    plain.resize(plain.len() + padding, 0x33);

    let key = grammers_crypto::AuthKey::from_bytes(auth_key());
    let key_bytes = key.to_bytes();
    let msg_key_large = grammers_crypto::sha256_concat(&[&key_bytes[88 + 8..88 + 8 + 32], &plain]);
    let msg_key: [u8; 16] = msg_key_large[8..24].try_into().unwrap();
    let a = grammers_crypto::sha256_concat(&[&msg_key, &key_bytes[8..8 + 36]]);
    let b = grammers_crypto::sha256_concat(&[&key_bytes[40 + 8..40 + 8 + 36], &msg_key]);
    let aes_key: [u8; 32] = std::array::from_fn(|i| if (8..24).contains(&i) { b[i] } else { a[i] });
    let aes_iv: [u8; 32] = std::array::from_fn(|i| if (8..24).contains(&i) { a[i] } else { b[i] });
    grammers_crypto::aes::ige_encrypt(&mut plain, &aes_key, &aes_iv);

    let mut packet = key.key_id().to_vec();
    packet.extend_from_slice(&msg_key);
    packet.extend_from_slice(&plain);
    packet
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

    let wrong_session_id = mtproto.session_id.wrapping_add(1);
    let mut packet = server_packet(wrong_session_id, 1, &[0; 4], 12);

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

// The same packet, captured and sent again by someone in between, was processed every time.
#[test]
fn ignores_repeated_messages() {
    let mut mtproto = Encrypted::build().finish(auth_key());
    let body = tl::enums::Updates::TooLong.to_bytes();
    let mut receive = |msg_id| {
        let mut packet = server_packet(mtproto.session_id, msg_id, &body, 12);
        let received = mtproto
            .deserialize(&mut packet)
            .map(|results| results.len());
        (received, mem::take(&mut mtproto.pending_ack))
    };

    assert_eq!(receive(101), (Ok(1), vec![]));
    assert_eq!(receive(101), (Ok(0), vec![101]));

    // Messages can arrive in any order, unless too many newer ones were received.
    assert_eq!(receive(99), (Ok(1), vec![]));
    for i in 0..MAX_RECEIVED_IDS as i64 {
        assert_eq!(receive(1001 + 2 * i), (Ok(1), vec![]));
    }
    assert_eq!(
        receive(101),
        (Err(DeserializeError::BadMessageId { got: 101 }), vec![])
    );
}

// None of these were checked, although the protocol requires it.
#[test]
fn rejects_messages_with_client_identifiers_or_bad_padding() {
    let mut mtproto = Encrypted::build().finish(auth_key());
    let mut receive = |msg_id, body: &[u8], padding| {
        mtproto
            .deserialize(&mut server_packet(
                mtproto.session_id,
                msg_id,
                body,
                padding,
            ))
            .map(|results| results.len())
    };

    let mut body = tl::enums::Updates::TooLong.to_bytes();
    assert_eq!(
        receive(4, &body, 12),
        Err(DeserializeError::BadMessageId { got: 4 })
    );
    assert_eq!(receive(1, &body, 1024 - 4), Ok(1));
    assert_eq!(
        receive(3, &body, 1024 + 12),
        Err(DeserializeError::BadPadding { got: 1036 })
    );
    body.resize(16, 0);
    assert_eq!(
        receive(3, &body, 0),
        Err(DeserializeError::BadPadding { got: 0 })
    );
}

// The server's times were used in arithmetic that could overflow, which panics in debug builds.
#[test]
fn extreme_server_times_do_not_overflow() {
    let mut mtproto = Encrypted::build().time_offset(i32::MIN).finish(auth_key());
    mtproto.salt_request_msg_id = Some(MsgId(9));
    let salt = |valid_since, salt| tl::types::FutureSalt {
        valid_since,
        valid_until: i32::MAX,
        salt,
    };
    let body = tl::enums::FutureSalts::Salts(tl::types::FutureSalts {
        req_msg_id: 9,
        now: i32::MAX,
        salts: tl::RawVec(vec![salt(i32::MIN, 1), salt(i32::MAX, 2)]),
    })
    .to_bytes();
    let message = manual_tl::Message {
        msg_id: 1,
        seq_no: 0,
        body,
    };
    mtproto.process_message(message, 0).unwrap();
    assert_eq!(mtproto.get_current_salt(), 1);

    let mut buffer = DequeBuffer::with_capacity(0, 0);
    mtproto.push(&mut buffer, REQUEST);
    assert_eq!(mtproto.get_current_salt(), 2);

    mtproto.correct_time_offset(1 << 63);
    mtproto.get_new_msg_id();
}

// Compressing a 512 KiB part took 12 ms and made it larger, on every upload.
#[test]
fn file_parts_are_not_compressed() {
    let push = |request: &[u8]| {
        let mut buffer = DequeBuffer::with_capacity(0, 0);
        let mut mtproto = Encrypted::build().finish(auth_key());
        mtproto.push(&mut buffer, request).unwrap();
        buffer.len() - manual_tl::Message::SIZE_OVERHEAD
    };

    let part = tl::functions::upload::SaveBigFilePart {
        file_id: 1,
        file_part: 0,
        file_total_parts: 1,
        bytes: vec![0; 4096],
    }
    .to_bytes();
    assert_eq!(push(&part), part.len());

    let message = tl::functions::messages::SetTyping {
        peer: tl::enums::InputPeer::PeerSelf,
        top_msg_id: None,
        action: tl::types::SendMessageTextDraftAction {
            can_stop: false,
            keep_on_stop: false,
            random_id: 1,
            text: tl::types::TextWithEntities {
                text: "a".repeat(4096),
                entities: Vec::new(),
            }
            .into(),
        }
        .into(),
    }
    .to_bytes();
    assert!(push(&message) < message.len() / 2);
}
