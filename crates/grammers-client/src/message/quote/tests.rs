// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
use super::find_quote;

#[test]
fn nearest_quote_is_found() {
    for (text, quote, offset, expected) in [
        ("one two one", "one", 0, Some(0)),
        ("one two one", "one", 3, Some(0)),
        ("one two one", "one", 5, Some(8)),
        ("one two one", "one", 100, Some(8)),
        ("one two one", "one", -100, Some(0)),
        ("one two one", "three", 0, None),
        // Two at the same distance.
        ("aba", "a", 1, Some(2)),
        ("one two one", "one", 4, Some(8)),
        // They overlap.
        ("aaaa", "aa", 1, Some(1)),
        // Emoji have 2 units, and other characters several bytes.
        ("👍👍 да да", "да", 5, Some(5)),
        ("👍👍 да да", "да", 7, Some(8)),
        ("👍👍", "👍", 1, Some(2)),
        ("text", "", 0, None),
        ("", "quote", 0, None),
        ("quot", "quote", 0, None),
        ("quote", "quote", 3, Some(0)),
    ] {
        assert_eq!(
            find_quote(text, quote, offset),
            expected,
            "{quote:?} at {offset} in {text:?}"
        );
    }
}

/// How `MessageQuote::search_quote` of TDLib looks for it.
fn find_like_tdlib(text: &str, quote: &str, offset: i32) -> Option<i32> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let quote: Vec<u16> = quote.encode_utf16().collect();
    let last = units.len() as i32 - quote.len() as i32;
    if quote.is_empty() || last < 0 {
        return None;
    }
    let is_there =
        |i: i32| (0..=last).contains(&i) && units[i as usize..].starts_with(quote.as_slice());
    let offset = offset.clamp(0, units.len() as i32 - 1);
    (0..=units.len() as i32)
        .flat_map(|i| [offset - i, offset + i + 1])
        .find(|&i| is_there(i))
}

#[test]
fn quotes_are_found_where_tdlib_finds_them() {
    let mut texts = vec![String::new()];
    let mut start = 0;
    for _ in 0..5 {
        let end = texts.len();
        for i in start..end {
            for c in ['a', 'é', '👍'] {
                texts.push(format!("{}{c}", texts[i]));
            }
        }
        start = end;
    }

    let mut found = 0;
    for text in &texts {
        for quote in texts.iter().take_while(|quote| quote.chars().count() <= 2) {
            for offset in -1..=11 {
                let expected = find_like_tdlib(text, quote, offset);
                assert_eq!(
                    find_quote(text, quote, offset),
                    expected,
                    "{quote:?} at {offset} in {text:?}"
                );
                found += usize::from(expected.is_some());
            }
        }
    }
    assert!(found > 10_000, "only {found} quotes were found");
}
