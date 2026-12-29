use super::*;

/// Returns a full abridged transport, and `n` bytes of input data for it.
fn setup_pack(n: usize) -> (Full, DequeBuffer<u8>) {
    let mut buffer = DequeBuffer::with_capacity(n, 0);
    for i in 0..n {
        buffer.push((i & 0xff) as u8);
    }
    (Full::new(), buffer)
}

#[test]
fn pack_empty() {
    let (mut transport, mut buffer) = setup_pack(0);
    transport.pack(&mut buffer);

    assert_eq!(&buffer[..], &[12, 0, 0, 0, 0, 0, 0, 0, 38, 202, 141, 50]);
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

    assert_eq!(&buffer[..4], &[140, 0, 0, 0]);
    assert_eq!(&buffer[4..8], &[0, 0, 0, 0]);
    assert_eq!(&buffer[8..8 + orig.len()], &orig[..]);
    assert_eq!(&buffer[8 + orig.len()..], &[134, 115, 149, 55]);
}

#[test]
fn pack_twice() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();

    let mut two_buffer = DequeBuffer::with_capacity(0, 0);
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[..]);

    buffer = orig.clone();
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[..]);

    assert_eq!(&buffer[..4], &[140, 0, 0, 0]);
    assert_eq!(&buffer[4..8], &[1, 0, 0, 0]);
    assert_eq!(&buffer[8..8 + orig.len()], &orig[..]);
    assert_eq!(&buffer[8 + orig.len()..], &[150, 9, 240, 74]);
}

#[test]
fn unpack_small() {
    let mut transport = Full::new();
    let mut buffer = DequeBuffer::with_capacity(3, 0);
    buffer.extend_back(&[0, 1, 3]);
    assert_eq!(transport.unpack(&mut buffer[..]), Err(Error::MissingBytes));
}

#[test]
fn unpack_normal() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    let offset = transport.unpack(&mut buffer[..]).unwrap();
    assert_eq!(&buffer[offset.data_range], &orig[..]);
}

#[test]
fn unpack_two_at_once() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();

    let mut two_buffer = DequeBuffer::with_capacity(0, 0);
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[..]);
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
fn unpack_bad_seq() {
    let (mut transport, mut buffer) = setup_pack(128);
    transport.pack(&mut buffer);
    buffer[4] = 1;

    assert_eq!(
        transport.unpack(&mut buffer[..]),
        Err(Error::BadSeq {
            expected: 0,
            got: 1,
        })
    );
}

#[test]
fn unpack_bad_crc() {
    let (mut transport, mut buffer) = setup_pack(128);
    transport.pack(&mut buffer);
    let len = buffer.len();
    buffer[len - 1] ^= 0xff;

    assert_eq!(
        transport.unpack(&mut buffer[..]),
        Err(Error::BadCrc {
            expected: 932541318,
            got: 3365237638,
        })
    );
}

#[test]
fn unpack_bad_status() {
    let mut transport = Full::new();
    let mut buffer = DequeBuffer::with_capacity(4, 0);
    buffer.extend_back(&(-404_i32).to_le_bytes());

    assert_eq!(
        transport.unpack(&mut buffer[..]),
        Err(Error::BadStatus { status: 404 })
    );
}

// Negating the status overflowed, which panics in debug builds.
#[test]
fn unpack_accepts_the_lowest_status() {
    let mut transport = Full::new();
    assert_eq!(
        transport.unpack(&mut i32::MIN.to_le_bytes()),
        Err(Error::BadStatus {
            status: 0x8000_0000
        })
    );
}
