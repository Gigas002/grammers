use super::*;

const REQUEST: &[u8] = b"Hey!";

#[test]
fn ensure_finalize_preserves_buffer() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtp = Plain::new();

    mtp.push(&mut buffer, REQUEST);
    mtp.finalize(&mut buffer);
    assert_eq!(&buffer[buffer.len() - REQUEST.len()..], REQUEST);
}

#[test]
fn ensure_only_one_push_allowed() {
    let mut buffer = DequeBuffer::with_capacity(0, 0);
    let mut mtp = Plain::new();

    assert!(mtp.push(&mut buffer, REQUEST).is_some());
    assert!(mtp.push(&mut buffer, REQUEST).is_none());
}

// Adding the header to the length overflowed, which panics in debug builds.
#[test]
fn rejects_the_largest_message_length() {
    let mut payload = 0i64.to_le_bytes().to_vec();
    payload.extend_from_slice(&1i64.to_le_bytes());
    payload.extend_from_slice(&i32::MAX.to_le_bytes());
    payload.extend_from_slice(&[0; 40]);
    assert!(matches!(
        Plain::new().deserialize(&mut payload),
        Err(DeserializeError::TooLongMessageLength { max_length: 40, .. })
    ));
}
