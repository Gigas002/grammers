// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Types relating to chat messages.
//!
//! Properties containing raw types are public and will either be called "raw" or prefixed with "raw_".\
//! Keep in mind that **these fields are not part of the semantic versioning guarantees**.

mod button;
#[cfg(feature = "drafts")]
mod draft;
mod forward_options;
mod input_message;
mod input_rich_message;
#[allow(clippy::module_inception)]
mod message;
mod pin_options;
mod quote;
mod reactions;
mod reply_markup;
mod reply_to;
mod send_options;

pub use button::{Button, Key};
#[cfg(feature = "drafts")]
pub use draft::Draft;
pub use forward_options::ForwardOptions;
pub use input_message::InputMessage;
pub use input_rich_message::InputRichMessage;
pub use message::Message;
pub use pin_options::PinOptions;
pub use quote::find_quote;
pub use reactions::InputReactions;
pub use reply_markup::ReplyMarkup;
pub use reply_to::ReplyTo;
pub use send_options::SendOptions;
