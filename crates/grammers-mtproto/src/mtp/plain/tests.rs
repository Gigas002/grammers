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
