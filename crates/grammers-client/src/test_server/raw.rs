// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Values as Telegram sends them, with nothing but what is required.

use grammers_session::types::PeerId;
use grammers_tl_types::{self as tl, Deserializable, Identifiable, Serializable};

/// A value of type `T` from its required fields, which have to include the flags.
pub(crate) fn from_fields<T: Identifiable, E: Deserializable>(fields: &[Vec<u8>]) -> E {
    let mut bytes = T::CONSTRUCTOR_ID.to_bytes();
    bytes.extend(fields.iter().flatten());
    E::from_bytes(&bytes).unwrap()
}

/// Flags without any of the optional fields.
pub(crate) fn no_flags() -> Vec<u8> {
    0u32.to_bytes()
}

pub(crate) fn text(text: &str) -> Vec<u8> {
    text.to_owned().to_bytes()
}

pub(crate) fn user(id: i64) -> tl::enums::User {
    from_fields::<tl::types::User, _>(&[no_flags(), no_flags(), id.to_bytes()])
}

/// A small group.
pub(crate) fn group(id: i64) -> tl::enums::Chat {
    from_fields::<tl::types::Chat, _>(&[
        no_flags(),
        id.to_bytes(),
        text("group"),
        tl::enums::ChatPhoto::Empty.to_bytes(),
        2i32.to_bytes(), // participants
        0i32.to_bytes(), // date
        0i32.to_bytes(), // version
    ])
}

/// A channel for posts.
pub(crate) fn channel(id: i64) -> tl::enums::Chat {
    let channel = from_fields::<tl::types::Channel, _>(&[
        no_flags(),
        no_flags(),
        id.to_bytes(),
        text("channel"),
        tl::enums::ChatPhoto::Empty.to_bytes(),
        0i32.to_bytes(), // date
    ]);
    match channel {
        tl::enums::Chat::Channel(channel) => tl::types::Channel {
            broadcast: true,
            access_hash: Some(id * 100),
            ..channel
        }
        .into(),
        other => other,
    }
}

/// A group with many members, of which you are one.
pub(crate) fn supergroup(id: i64) -> tl::types::Channel {
    let tl::enums::Chat::Channel(channel) = channel(id) else {
        unreachable!()
    };
    tl::types::Channel {
        broadcast: false,
        megagroup: true,
        ..channel
    }
}

/// The full information of a channel or supergroup.
pub(crate) fn full_channel(id: i64) -> tl::types::ChannelFull {
    let zeros = 0i32.to_bytes();
    let mut bots = Vec::<tl::enums::BotInfo>::new().to_bytes();
    bots.extend(&zeros); // pts
    let photo = tl::enums::Photo::from(tl::types::PhotoEmpty { id: 0 });
    let full = from_fields::<tl::types::ChannelFull, _>(&[
        no_flags(),
        no_flags(),
        id.to_bytes(),
        text(""),
        zeros.repeat(3), // read and unread messages
        photo.to_bytes(),
        notify_settings(),
        bots,
    ]);
    let tl::enums::ChatFull::ChannelFull(full) = full else {
        unreachable!()
    };
    full
}

pub(crate) fn message(id: i32, peer: PeerId) -> tl::types::Message {
    let message = from_fields::<tl::types::Message, _>(&[
        no_flags(),
        no_flags(),
        id.to_bytes(),
        tl::enums::Peer::from(peer).to_bytes(),
        0i32.to_bytes(), // date
        text("text"),
    ]);
    let tl::enums::Message::Message(message) = message else {
        unreachable!()
    };
    message
}

pub(crate) fn notify_settings() -> Vec<u8> {
    let mut bytes = tl::types::PeerNotifySettings::CONSTRUCTOR_ID.to_bytes();
    bytes.extend(no_flags());
    bytes
}

pub(crate) fn photo(id: i64) -> tl::enums::Photo {
    tl::types::Photo {
        has_stickers: false,
        id,
        access_hash: 0,
        file_reference: Vec::new(),
        date: 0,
        sizes: Vec::new(),
        video_sizes: None,
        dc_id: 2,
    }
    .into()
}
