// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
/// Finds where a quote is in the text of a message, in UTF-16 code units.
///
/// The text may have been edited after it was quoted, so the quote can be in another place than
/// `offset`, which is where it was. If it's there more than once, the nearest one is returned.
///
/// This is what [`ReplyTo::quote_offset`](super::ReplyTo::quote_offset) needs, or what an application
/// can highlight when it goes to the message that was replied to.
///
/// # Examples
///
/// ```
/// use grammers_client::message::find_quote;
///
/// assert_eq!(find_quote("Hi! It's 5 or 5.", "5", 13), Some(14));
/// assert_eq!(find_quote("Hi! It's 5 or 5.", "6", 13), None);
/// ```
pub fn find_quote(text: &str, quote: &str, offset: i32) -> Option<i32> {
    if quote.is_empty() {
        return None;
    }
    let mut next = 0;
    text.char_indices()
        .filter_map(|(i, c)| {
            let found = next;
            next += c.len_utf16() as i32;
            text[i..].starts_with(quote).then_some(found)
        })
        // Between two at the same distance, TDLib prefers the last one.
        .min_by_key(|&found| (found.abs_diff(offset), found < offset))
}

#[cfg(test)]
mod tests;
