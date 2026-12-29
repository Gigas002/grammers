use super::*;

/// Returns a full intermediate transport, and `n` bytes of input data for it.
fn setup_pack(n: usize) -> (Intermediate, DequeBuffer<u8>) {
    let mut buffer = DequeBuffer::with_capacity(n, 0);
    for i in 0..n {
        buffer.push((i & 0xff) as u8);
    }
    (Intermediate::new(), buffer)
}

#[test]
fn pack_empty() {
    let (mut transport, mut buffer) = setup_pack(0);
    transport.pack(&mut buffer);
    assert_eq!(&buffer[..], &[0xee, 0xee, 0xee, 0xee, 0, 0, 0, 0]);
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
    assert_eq!(&buffer[..8], &[0xee, 0xee, 0xee, 0xee, 128, 0, 0, 0]);
    assert_eq!(&buffer[8..buffer.len()], &orig[..]);
}

#[test]
fn unpack_small() {
    let mut transport = Intermediate::new();
    let mut buffer = DequeBuffer::with_capacity(1, 0);
    buffer.extend_back(&[1]);
    assert_eq!(transport.unpack(&mut buffer[..],), Err(Error::MissingBytes));
}

#[test]
fn unpack_normal() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();
    transport.pack(&mut buffer);
    let n = 4; // init bytes
    let offset = transport.unpack(&mut buffer[n..]).unwrap();
    assert_eq!(&buffer[n..][offset.data_range], &orig[..]);
}

#[test]
fn unpack_two_at_once() {
    let (mut transport, mut buffer) = setup_pack(128);
    let orig = buffer.clone();

    let mut two_buffer = DequeBuffer::with_capacity(0, 0);
    transport.pack(&mut buffer);
    two_buffer.extend_back(&buffer[4..]); // init bytes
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
fn unpack_bad_status() {
    let mut transport = Intermediate::new();
    let mut buffer = DequeBuffer::with_capacity(8, 0);
    buffer.extend_back(&(4_i32).to_le_bytes());
    buffer.extend_back(&(-404_i32).to_le_bytes());

    assert_eq!(
        transport.unpack(&mut buffer[..]),
        Err(Error::BadStatus { status: 404 })
    );
}

// The header's own 4 bytes were not counted, so a packet split anywhere in its last
// 4 bytes was reported as complete and slicing it panicked.
#[test]
fn unpack_waits_for_the_last_bytes_of_a_split_packet() {
    let mut transport = Intermediate::new();
    let mut packet = 40i32.to_le_bytes().to_vec();
    packet.extend_from_slice(&[7; 40]);

    for received in 0..packet.len() {
        assert_eq!(
            transport.unpack(&mut packet[..received]),
            Err(Error::MissingBytes),
            "{received} bytes received"
        );
    }
    assert_eq!(
        transport.unpack(&mut packet),
        Ok(UnpackedOffset {
            data_range: 4..44,
            next_offset: 44,
        })
    );
}

// A status split after its header read past the end of the buffer.
#[test]
fn unpack_waits_for_a_split_status() {
    let mut transport = Intermediate::new();
    let mut packet = 4i32.to_le_bytes().to_vec();
    assert_eq!(transport.unpack(&mut packet), Err(Error::MissingBytes));

    packet.extend_from_slice(&(-404i32).to_le_bytes());
    assert_eq!(
        transport.unpack(&mut packet),
        Err(Error::BadStatus { status: 404 })
    );
}
