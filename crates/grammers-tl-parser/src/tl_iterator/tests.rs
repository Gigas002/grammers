use super::*;
use crate::errors::ParseError;

#[test]
fn parse_bad_separator() {
    let mut it = TlIterator::new("---foo---");
    assert_eq!(it.next(), Some(Err(ParseError::UnknownSeparator)));
    assert_eq!(it.next(), None);
}

#[test]
fn parse_file() {
    let mut it = TlIterator::new(
        "
        // leading; comment
        first#1 = t; // inline comment
        second and bad;
        third#3 = t;
        // trailing comment
    ",
    );

    assert_eq!(it.next().unwrap().unwrap().id, 1);
    assert!(it.next().unwrap().is_err());
    assert_eq!(it.next().unwrap().unwrap().id, 3);
    assert_eq!(it.next(), None);
}
