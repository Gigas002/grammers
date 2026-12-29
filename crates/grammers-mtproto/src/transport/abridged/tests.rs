use super::*;

/// Returns a new abridged transport, and `n` bytes of input data for it.
fn setup_pack(n: usize) -> (Abridged, DequeBuffer<u8>) {
    let mut buffer = DequeBuffer::with_capacity(n, 0);
    for i in 0..n {
        buffer.push((i & 0xff) as u8);
    }
    (Abridged::new(), buffer)
}

#[test]
fn pack_empty() {
    let (mut transport, mut buffer) = setup_pack(0);
    transport.pack(&mut buffer);
    assert_eq!(&buffer[..], &[0xef, 0]);
}

#[test]
#[should_panic]
fn pack_non_padded() {
    let (mut transport, mut buffer) = setup_pack(7);
    transport.pack(&mut buffer);
}

#[test]
fn pack_normal() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    assert_eq!(&buffer[..2], &[0xef, 32]);
    assert_eq!(&buffer[2..], &orig[..]);
}

#[test]
fn pack_large() {
    let (mut transport, mut buffer) = setup_pack(1024);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    assert_eq!(&buffer[..5], &[0xef, 127, 0, 1, 0]);
    assert_eq!(&buffer[5..], &orig[..]);
}

#[test]
fn unpack_small() {
    let mut transport = Abridged::new();
    let mut buffer = DequeBuffer::with_capacity(1, 0);
    buffer.extend_back(&[1]);
    assert_eq!(transport.unpack(&mut buffer[..]), Err(Error::MissingBytes));
}

#[test]
fn unpack_normal() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    let n = 1; // init byte
    let offset = transport.unpack(&mut buffer[n..][..]).unwrap();
    assert_eq!(&buffer[n..][offset.data_range], &orig[..]);
}

#[test]
fn unpack_two_at_once() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();

    let mut two_buffer = DequeBuffer::with_capacity(0, 0);
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[1..]); // init byte
    let single_size = two_buffer.len();

    buffer = orig.clone();
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[..]);

    let offset = transport.unpack(&mut two_buffer[..]).unwrap();
    assert_eq!(&buffer[offset.data_range], &orig[..]);
    assert_eq!(offset.next_offset, single_size);

    let n = offset.next_offset;
    let offset = transport.unpack(&mut two_buffer[n..]).unwrap();
    assert_eq!(&buffer[offset.data_range], &orig[..]);
}

#[test]
fn unpack_large() {
    let (mut transport, mut buffer) = setup_pack(1024);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    let n = 1; // init byte
    let offset = transport.unpack(&mut buffer[n..]).unwrap();
    assert_eq!(&buffer[n..][offset.data_range], &orig[..]);
}

#[test]
fn unpack_bad_status() {
    let mut transport = Abridged::new();
    let mut buffer = DequeBuffer::with_capacity(5, 0);
    buffer.push(1u8);
    buffer.extend_back(&(-404_i32).to_le_bytes());

    assert_eq!(
        transport.unpack(&mut buffer[..]),
        Err(Error::BadStatus { status: 404 })
    );
}

// Any short packet whose first 4 bytes were negative as an `i32` was taken for a status.
// Encrypted packets begin with the `auth_key_id`, so about half of all the authorization
// keys could not be used at all.
#[test]
fn unpack_does_not_take_a_negative_first_word_for_a_status() {
    let mut transport = Abridged::new();
    let mut packet = vec![10u8];
    packet.extend_from_slice(&(-404i32).to_le_bytes());
    packet.extend_from_slice(&[7; 36]);
    assert_eq!(
        transport.unpack(&mut packet),
        Ok(UnpackedOffset {
            data_range: 1..41,
            next_offset: 41,
        })
    );

    let mut status = vec![1u8];
    status.extend_from_slice(&(-404i32).to_le_bytes());
    assert_eq!(
        transport.unpack(&mut status),
        Err(Error::BadStatus { status: 404 })
    );
}

// The 3-byte length was sign-extended: with its top bit set, the range was past the buffer.
#[test]
fn unpack_reads_the_long_length_as_unsigned() {
    let mut transport = Abridged::new();
    let mut packet = vec![0x7f, 0, 0, 0x80, 1, 2, 3, 4];
    assert_eq!(transport.unpack(&mut packet), Err(Error::MissingBytes));
}
