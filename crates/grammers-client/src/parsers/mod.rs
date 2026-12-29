// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Text parsers and typed entity helpers to separate or combine formatting entities in messages.
//!
//! Keep in mind that the raw `tl::enums::MessageEntity` functions deal with raw types,
//! which are not part of the semantic versioning of this crate.

mod common;
#[cfg(feature = "entities")]
pub mod entities;
#[cfg(feature = "html")]
mod html;
#[cfg(feature = "markdown")]
mod markdown;

#[cfg(feature = "entities")]
pub use entities::{
    EntityKind, FormattedDateFlags, TypedEntity, decode_entities, encode_entities,
    parse_telegram_markdown, utf8_offset_to_utf16, utf16_offset_to_utf8, utf16_range_to_utf8,
};
#[cfg(feature = "html")]
pub use html::{generate_html_message, parse_html_message};
#[cfg(feature = "markdown")]
pub use markdown::{generate_markdown_message, parse_markdown_message};
