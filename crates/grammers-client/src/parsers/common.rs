// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

#![cfg(any(feature = "entities", feature = "markdown", feature = "html"))]

#[cfg(any(feature = "markdown", feature = "html"))]
use std::cmp::Ordering;
#[cfg(any(feature = "markdown", feature = "html"))]
use std::fmt::{self, Write as _};

#[cfg(feature = "html")]
use jiff::Timestamp;

pub const MENTION_URL_PREFIX: &str = "tg://user?id=";

/// The length of a string, according to Telegram (UTF-16 code units).
///
/// Telegram considers the length of the string with surrogate pairs.
pub fn telegram_string_len(string: &str) -> i32 {
    // https://en.wikipedia.org/wiki/Plane_(Unicode)#Overview
    i32::try_from(string.encode_utf16().count()).unwrap_or(i32::MAX)
}

/// Updates the length of the latest `MessageEntity` inside the specified vector.
///
/// Safely ignores unmatched closing tags instead of panicking.
#[cfg(any(feature = "markdown", feature = "html"))]
macro_rules! update_entity_len {
    ( $ty:ident($end_offset:expr) in $vector:expr ) => {
        let mut remove = false;
        let end_offset = $end_offset;
        let pos = $vector.iter_mut().rposition(|e| match e {
            tl::enums::MessageEntity::$ty(e) => {
                if e.length == 0 {
                    e.length = (end_offset - e.offset).max(0);
                    remove = e.length == 0;
                    true
                } else {
                    false
                }
            }
            _ => false,
        });

        if remove && let Some(idx) = pos {
            $vector.remove(idx);
        }
    };
}
#[cfg(any(feature = "markdown", feature = "html"))]
pub(crate) use update_entity_len;

/// Represents the edge before or after a position.
/// Note that `After` sorts first, because it must be applied before the next `Before`.
#[cfg(any(feature = "markdown", feature = "html"))]
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Edge {
    After,
    Before,
}

/// Represents an insertion position that can be accurately sorted.
#[cfg(any(feature = "markdown", feature = "html"))]
#[derive(Debug, PartialEq, Eq)]
pub struct Position {
    offset: i32,
    edge: Edge,
    index: usize,
    part: u8,
}

#[cfg(any(feature = "markdown", feature = "html"))]
impl Ord for Position {
    fn cmp(&self, other: &Self) -> Ordering {
        self.offset
            .cmp(&other.offset)
            .then_with(|| self.edge.cmp(&other.edge))
            .then_with(|| match self.edge {
                Edge::Before => self.index.cmp(&other.index),
                Edge::After => other.index.cmp(&self.index),
            })
            .then_with(|| self.part.cmp(&other.part))
    }
}

#[cfg(any(feature = "markdown", feature = "html"))]
impl PartialOrd for Position {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Represents a borrowed or owned segment of text to insert.
#[cfg(any(feature = "markdown", feature = "html"))]
#[derive(Debug)]
pub enum Segment<'a> {
    Fixed(&'static str),
    #[cfg(feature = "markdown")]
    String(&'a str),
    /// The value of an HTML attribute.
    #[cfg(feature = "html")]
    Attribute(&'a str),
    Number(i64),
    #[cfg(feature = "html")]
    Timestamp(Timestamp),
}

#[cfg(any(feature = "markdown", feature = "html"))]
impl<'a> Segment<'a> {
    fn len(&self) -> usize {
        match self {
            Self::Fixed(s) => s.len(),
            #[cfg(feature = "markdown")]
            Self::String(s) => s.len(),
            #[cfg(feature = "html")]
            Self::Attribute(s) => s.len(),
            Self::Number(n) => {
                let minus_sign = usize::from(*n < 0);
                let digits = n
                    .unsigned_abs()
                    .checked_ilog10()
                    .map_or(1, |d| d as usize + 1);
                minus_sign + digits
            }
            #[cfg(feature = "html")]
            Self::Timestamp(_) => 25, // "2000-01-01T00:00:00+00:00".len()
        }
    }
}

#[cfg(any(feature = "markdown", feature = "html"))]
impl<'a> fmt::Display for Segment<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(s) => f.write_str(s),
            #[cfg(feature = "markdown")]
            Self::String(s) => f.write_str(s),
            #[cfg(feature = "html")]
            Self::Attribute(s) => s.chars().try_for_each(|ch| match escape_html(ch) {
                Some(escaped) => f.write_str(escaped),
                None => f.write_char(ch),
            }),
            Self::Number(s) => write!(f, "{s}"),
            #[cfg(feature = "html")]
            Self::Timestamp(t) => write!(f, "{t}"),
        }
    }
}

/// Shorthand to create a position with `Edge::Before`.
#[cfg(any(feature = "markdown", feature = "html"))]
#[inline(always)]
pub fn before(index: usize, part: u8, offset: i32) -> Position {
    Position {
        index,
        offset: offset.max(0),
        edge: Edge::Before,
        part,
    }
}

/// Shorthand to create a position with `Edge::After`.
#[cfg(any(feature = "markdown", feature = "html"))]
#[inline(always)]
pub fn after(index: usize, part: u8, offset: i32) -> Position {
    Position {
        index,
        offset: offset.max(0),
        edge: Edge::After,
        part,
    }
}

/// How to write a character in HTML, if it has a meaning in it.
#[cfg(feature = "html")]
pub fn escape_html(ch: char) -> Option<&'static str> {
    match ch {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        _ => None,
    }
}

/// Inject multiple text segments into a message, whose characters are replaced by what `escape`
/// returns for them.
///
/// The insertions do not need to be sorted before-hand, as this method takes care of that.
/// Offsets are measured in UTF-16 code units; negative offsets clamp to `0`, offsets past
/// the end append to the tail, and offsets landing mid-surrogate-pair snap to the next valid
/// character boundary without panicking or corrupting UTF-8.
#[cfg(any(feature = "markdown", feature = "html"))]
pub fn inject_into_message<'a, I>(
    message: &str,
    insertions: I,
    escape: impl Fn(char) -> Option<&'static str>,
) -> String
where
    I: IntoIterator<Item = (Position, Segment<'a>)>,
{
    let mut insertions = insertions
        .into_iter()
        .map(|(mut pos, seg)| {
            if pos.offset < 0 {
                pos.offset = 0;
            }
            (pos, seg)
        })
        .collect::<Vec<_>>();

    let mut result = String::with_capacity(
        message.len() + insertions.iter().map(|(_, what)| what.len()).sum::<usize>(),
    );

    insertions.sort_unstable_by(|(a, _), (b, _)| b.cmp(a)); // sort in reverse so we can pop

    let mut utf16_pos = 0usize;
    for ch in message.chars() {
        while let Some((at, _)) = insertions.last() {
            if (at.offset as usize) <= utf16_pos {
                let (_, what) = insertions.pop().expect("checked Some");
                let _ = write!(result, "{what}");
            } else {
                break;
            }
        }
        match escape(ch) {
            Some(escaped) => result.push_str(escaped),
            None => result.push(ch),
        }
        utf16_pos += ch.len_utf16();
    }

    while let Some((_, what)) = insertions.pop() {
        let _ = write!(result, "{what}");
    }

    result
}
