use super::*;

/// Pretty-print a ring buffer, including values, capacity, and head position.
fn repr(ring: &DequeBuffer<u8>) -> String {
    use std::fmt::Write as _;

    let mut repr = String::new();
    repr.push('[');
    ring.buffer.iter().enumerate().for_each(|(i, c)| {
        repr.push(if ring.head == i { '|' } else { ' ' });
        write!(repr, "{c}").unwrap();
    });
    repr.push(if ring.head == ring.buffer.len() {
        '|'
    } else {
        ' '
    });
    (ring.buffer.len()..ring.buffer.capacity()).for_each(|_| {
        repr.push('?');
        repr.push(' ');
    });
    repr.push(']');
    repr
}

#[allow(clippy::len_zero)]
fn sanity_checks(ring: &DequeBuffer<u8>) {
    assert_eq!(ring.as_ref().len(), ring.len());
    assert_eq!(ring.is_empty(), ring.len() == 0);
}

#[test]
fn initialization() {
    let buffer = DequeBuffer::<u8>::with_capacity(0, 0);
    sanity_checks(&buffer);
    assert!(buffer.is_empty());
    assert_eq!(repr(&buffer), "[|]");

    let buffer = DequeBuffer::<u8>::with_capacity(0, 4);
    sanity_checks(&buffer);
    assert!(buffer.is_empty());
    assert_eq!(repr(&buffer), "[ 0 0 0 0|]");

    let buffer = DequeBuffer::<u8>::with_capacity(4, 0);
    sanity_checks(&buffer);
    assert!(buffer.is_empty());
    assert_eq!(repr(&buffer), "[|? ? ? ? ]");

    let buffer = DequeBuffer::<u8>::with_capacity(2, 4);
    sanity_checks(&buffer);
    assert!(buffer.is_empty());
    assert_eq!(repr(&buffer), "[ 0 0 0 0|? ? ]");
}

#[test]
fn shift_extends_if_needed() {
    let mut buffer = DequeBuffer::<u8>::with_capacity(2, 4);

    buffer.extend_front(&[3, 3, 3]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[ 0|3 3 3 ? ? ]");

    buffer.extend_front(&[1]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[|1 3 3 3 ? ? ]");

    buffer.extend_front(&[2, 2]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[|2 2 1 3 3 3 ]");

    let mut buffer = DequeBuffer::<u8>::with_capacity(2, 4);

    buffer.extend_front(&[5, 5, 5, 5, 5]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[|5 5 5 5 5 ? ]");

    buffer.extend_front(&[2, 2]);
    sanity_checks(&buffer);
    assert!(repr(&buffer).starts_with("[|2 2 5 5 5 5 5 ?")); // don't assume Vec's growth
}

#[test]
fn mutates_as_expected() {
    let mut buffer = DequeBuffer::<u8>::with_capacity(6, 4);

    buffer.extend_back(&[1, 2]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[ 0 0 0 0|1 2 ? ? ? ? ]");

    buffer.push(3);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[ 0 0 0 0|1 2 3 ? ? ? ]");

    buffer.extend_front(&[4, 5, 6]);
    sanity_checks(&buffer);
    assert_eq!(repr(&buffer), "[ 0|4 5 6 1 2 3 ? ? ? ]");

    buffer.clear();
    assert_eq!(repr(&buffer), "[ 0 0 0 0|? ? ? ? ? ? ]");
}
