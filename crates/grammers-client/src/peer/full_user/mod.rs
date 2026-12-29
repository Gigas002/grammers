// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::fmt;

use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::{Peer, PeerMap, User};
use crate::media::Photo;

#[cfg(test)]
mod tests;

/// The archive is a folder with this identifier.
pub(super) const ARCHIVE: i32 = 1;

/// Everything about a user, including what is only seen in their profile.
///
/// It's returned by [`Client::full_user`](crate::Client::full_user).
#[derive(Clone)]
pub struct FullUser {
    pub raw: tl::types::UserFull,
    user: User,
    peers: PeerMap,
}

/// The day when someone was born.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Birthday {
    /// From 1 to 31.
    pub day: i32,
    /// From 1 to 12.
    pub month: i32,
    /// It may be hidden, unlike the rest.
    pub year: Option<i32>,
}

impl fmt::Debug for FullUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.raw.fmt(f)
    }
}

impl FullUser {
    /// Returns `None` if the user isn't among the peers.
    pub(crate) fn new(raw: tl::types::UserFull, peers: PeerMap) -> Option<Self> {
        let user = match peers.get(PeerId::user_unchecked(raw.id))? {
            Peer::User(user) => user.clone(),
            _ => return None,
        };
        Some(Self { raw, user, peers })
    }

    /// Who it is.
    pub fn user(&self) -> &User {
        &self.user
    }

    /// The text that the user wrote about themselves, or the short description of a bot.
    pub fn bio(&self) -> Option<&str> {
        self.raw.about.as_deref()
    }

    /// When the user was born, if you can see it.
    pub fn birthday(&self) -> Option<Birthday> {
        let tl::enums::Birthday::Birthday(birthday) = self.raw.birthday.as_ref()?;
        Some(Birthday {
            day: birthday.day,
            month: birthday.month,
            year: birthday.year,
        })
    }

    /// The photo that you see in the profile: the one that you chose for the user, theirs, or the one
    /// that they show to people who can't see it.
    pub fn photo(&self) -> Option<Photo> {
        [
            &self.raw.personal_photo,
            &self.raw.profile_photo,
            &self.raw.fallback_photo,
        ]
        .into_iter()
        .flatten()
        .find(|photo| matches!(photo, tl::enums::Photo::Photo(_)))
        .map(|photo| Photo::from_raw(photo.clone()))
    }

    /// The note that you wrote about the user, which nobody else sees.
    pub fn note(&self) -> Option<&str> {
        let tl::enums::TextWithEntities::Entities(note) = self.raw.note.as_ref()?;
        Some(&note.text)
    }

    /// The channel that is shown in the profile, and its last message.
    pub fn personal_channel(&self) -> Option<(PeerId, Option<i32>)> {
        let id = PeerId::channel_unchecked(self.raw.personal_channel_id?);
        Some((id, self.raw.personal_channel_message))
    }

    /// Whether you blocked the user, so that they can't write to you.
    pub fn is_blocked(&self) -> bool {
        self.raw.blocked
    }

    /// Whether you don't let the user see your stories.
    pub fn is_blocked_from_stories(&self) -> bool {
        self.raw.blocked_my_stories_from
    }

    /// Whether the chat with the user is in the archive.
    pub fn is_archived(&self) -> bool {
        self.raw.folder_id == Some(ARCHIVE)
    }

    /// Whether you can call the user.
    pub fn can_be_called(&self) -> bool {
        self.raw.phone_calls_available && !self.raw.phone_calls_private
    }

    /// Whether calls with the user can have video.
    pub fn supports_video_calls(&self) -> bool {
        self.raw.video_calls_available
    }

    /// How many groups you are in together with the user.
    pub fn common_chats_count(&self) -> usize {
        self.raw.common_chats_count.max(0) as usize
    }

    /// The last pinned message of the chat with the user.
    pub fn pinned_message_id(&self) -> Option<i32> {
        self.raw.pinned_msg_id
    }

    /// After how many seconds new messages in the chat are deleted.
    pub fn ttl_period(&self) -> Option<i32> {
        self.raw.ttl_period
    }

    /// The text that a bot shows before it's started.
    pub fn bot_description(&self) -> Option<&str> {
        self.bot_info()?.description.as_deref()
    }

    /// The commands of a bot, and what they do.
    pub fn bot_commands(&self) -> Vec<(&str, &str)> {
        self.bot_info().map(bot_commands).unwrap_or_default()
    }

    fn bot_info(&self) -> Option<&tl::types::BotInfo> {
        let tl::enums::BotInfo::Info(info) = self.raw.bot_info.as_ref()?;
        Some(info)
    }

    /// Someone mentioned here, such as the channel of [`Self::personal_channel`].
    pub fn mentioned_peer(&self, id: PeerId) -> Option<&Peer> {
        self.peers.get(id)
    }
}

/// The name and the description of each command.
pub(super) fn bot_commands(info: &tl::types::BotInfo) -> Vec<(&str, &str)> {
    info.commands
        .iter()
        .flatten()
        .map(|command| {
            let tl::enums::BotCommand::Command(command) = command;
            (command.command.as_str(), command.description.as_str())
        })
        .collect()
}
