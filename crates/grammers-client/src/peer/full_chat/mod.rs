// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::fmt;
use std::time::Duration;

use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::full_user::{ARCHIVE, bot_commands};
use super::{Participant, Peer, PeerMap};
use crate::media::Photo;

#[cfg(test)]
mod tests;

/// Everything about a group, channel or community, including what is only seen in its profile.
///
/// It's returned by [`Client::full_chat`](crate::Client::full_chat). What a kind of chat doesn't
/// have is empty.
#[derive(Clone)]
pub struct FullChat {
    pub raw: tl::enums::ChatFull,
    peer: Peer,
    peers: PeerMap,
}

impl fmt::Debug for FullChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.raw.fmt(f)
    }
}

/// A field that small groups and channels have, but not communities.
macro_rules! field {
    ($self:ident.$field:ident) => {
        match &$self.raw {
            tl::enums::ChatFull::Full(chat) => chat.$field.as_ref(),
            tl::enums::ChatFull::ChannelFull(channel) => channel.$field.as_ref(),
            tl::enums::ChatFull::CommunityFull(_) => None,
        }
    };
}

impl FullChat {
    /// Returns `None` if the chat isn't among the peers.
    pub(crate) fn new(raw: tl::enums::ChatFull, peers: PeerMap) -> Option<Self> {
        let id = match &raw {
            tl::enums::ChatFull::Full(chat) => PeerId::chat_unchecked(chat.id),
            tl::enums::ChatFull::ChannelFull(channel) => PeerId::channel_unchecked(channel.id),
            tl::enums::ChatFull::CommunityFull(community) => {
                PeerId::channel_unchecked(community.id)
            }
        };
        let peer = peers.get(id)?.clone();
        Some(Self { raw, peer, peers })
    }

    /// The group, channel or community.
    pub fn peer(&self) -> &Peer {
        &self.peer
    }

    /// The description, which is empty if there's none.
    pub fn description(&self) -> &str {
        match &self.raw {
            tl::enums::ChatFull::Full(chat) => &chat.about,
            tl::enums::ChatFull::ChannelFull(channel) => &channel.about,
            tl::enums::ChatFull::CommunityFull(community) => &community.about,
        }
    }

    /// The photo in its full size.
    pub fn photo(&self) -> Option<Photo> {
        let photo = match &self.raw {
            tl::enums::ChatFull::Full(chat) => chat.chat_photo.as_ref()?,
            tl::enums::ChatFull::ChannelFull(channel) => &channel.chat_photo,
            tl::enums::ChatFull::CommunityFull(community) => &community.chat_photo,
        };
        matches!(photo, tl::enums::Photo::Photo(_)).then(|| Photo::from_raw(photo.clone()))
    }

    /// The members of a small group, with their roles.
    ///
    /// Those of other chats aren't here: they can be found with
    /// [`Client::iter_participants`](crate::Client::iter_participants).
    pub fn members(&self) -> Vec<Participant> {
        let tl::enums::ChatFull::Full(chat) = &self.raw else {
            return Vec::new();
        };
        let participants = match chat.participants.clone() {
            tl::enums::ChatParticipants::Forbidden(chat) => {
                chat.self_participant.into_iter().collect()
            }
            tl::enums::ChatParticipants::Participants(chat) => chat.participants,
        };
        let mut peers = self.peers.handle();
        participants
            .into_iter()
            .filter_map(|participant| Participant::from_raw_chat(&mut peers, participant))
            .collect()
    }

    /// How many members there are, if you can know it.
    pub fn members_count(&self) -> Option<usize> {
        let count = match &self.raw {
            tl::enums::ChatFull::Full(chat) => match &chat.participants {
                tl::enums::ChatParticipants::Participants(chat) => {
                    return Some(chat.participants.len());
                }
                tl::enums::ChatParticipants::Forbidden(_) => return None,
            },
            tl::enums::ChatFull::ChannelFull(channel) => channel.participants_count,
            tl::enums::ChatFull::CommunityFull(_) => None,
        };
        to_count(count)
    }

    /// How many administrators there are, if you are one of them.
    pub fn admins_count(&self) -> Option<usize> {
        match &self.raw {
            tl::enums::ChatFull::Full(_) => None,
            tl::enums::ChatFull::ChannelFull(channel) => to_count(channel.admins_count),
            tl::enums::ChatFull::CommunityFull(community) => to_count(community.admins_count),
        }
    }

    /// How many people can't come back, if you are an administrator.
    pub fn removed_count(&self) -> Option<usize> {
        match &self.raw {
            tl::enums::ChatFull::Full(_) => None,
            tl::enums::ChatFull::ChannelFull(channel) => to_count(channel.kicked_count),
            tl::enums::ChatFull::CommunityFull(community) => to_count(community.kicked_count),
        }
    }

    /// How many members can't do everything that others can, if you are an administrator.
    pub fn restricted_count(&self) -> Option<usize> {
        to_count(self.channel()?.banned_count)
    }

    /// How many members are online, in a large group.
    pub fn online_count(&self) -> Option<usize> {
        to_count(self.channel()?.online_count)
    }

    /// How many people ask to join, if you can accept them.
    pub fn join_requests_count(&self) -> usize {
        to_count(field!(self.requests_pending).copied()).unwrap_or(0)
    }

    /// The main invite link, if you can see it.
    pub fn invite_link(&self) -> Option<&str> {
        match field!(self.exported_invite)? {
            tl::enums::ExportedChatInvite::ChatInviteExported(invite) => Some(&invite.link),
            tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests => None,
        }
    }

    /// The last pinned message.
    pub fn pinned_message_id(&self) -> Option<i32> {
        field!(self.pinned_msg_id).copied()
    }

    /// After how many seconds new messages are deleted.
    pub fn ttl_period(&self) -> Option<i32> {
        field!(self.ttl_period).copied()
    }

    /// Whether it's in the archive.
    pub fn is_archived(&self) -> bool {
        field!(self.folder_id) == Some(&ARCHIVE)
    }

    /// The group where the posts of a channel are discussed, or the channel whose posts are discussed
    /// in a group.
    pub fn linked_chat(&self) -> Option<PeerId> {
        let id = self.channel()?.linked_chat_id?;
        Some(PeerId::channel_unchecked(id))
    }

    /// The small group that this one was before, and its last message.
    pub fn migrated_from(&self) -> Option<(PeerId, Option<i32>)> {
        let channel = self.channel()?;
        let id = PeerId::chat_unchecked(channel.migrated_from_chat_id?);
        Some((id, channel.migrated_from_max_id))
    }

    /// How long members have to wait between their messages.
    pub fn slow_mode(&self) -> Option<Duration> {
        let seconds = self.channel()?.slowmode_seconds?;
        Some(Duration::from_secs(seconds.max(0) as u64))
    }

    /// Whether you can see the list of members.
    pub fn can_view_members(&self) -> bool {
        match &self.raw {
            tl::enums::ChatFull::Full(chat) => {
                matches!(
                    chat.participants,
                    tl::enums::ChatParticipants::Participants(_)
                )
            }
            tl::enums::ChatFull::ChannelFull(channel) => channel.can_view_participants,
            tl::enums::ChatFull::CommunityFull(_) => false,
        }
    }

    /// Whether you can see the statistics.
    pub fn can_view_statistics(&self) -> bool {
        self.channel().is_some_and(|channel| channel.can_view_stats)
    }

    /// Whether new members can't see the messages from before they joined.
    pub fn is_history_hidden(&self) -> bool {
        self.channel()
            .is_some_and(|channel| channel.hidden_prehistory)
    }

    /// The bots in it with the name and description of their commands.
    pub fn bot_commands(&self) -> Vec<(PeerId, Vec<(&str, &str)>)> {
        let bots = match &self.raw {
            tl::enums::ChatFull::Full(chat) => chat.bot_info.as_deref().unwrap_or_default(),
            tl::enums::ChatFull::ChannelFull(channel) => &channel.bot_info,
            tl::enums::ChatFull::CommunityFull(_) => &[],
        };
        bots.iter()
            .filter_map(|tl::enums::BotInfo::Info(info)| {
                let id = PeerId::user_unchecked(info.user_id?);
                Some((id, bot_commands(info)))
            })
            .collect()
    }

    /// Someone mentioned here, such as the channel of [`Self::linked_chat`].
    pub fn mentioned_peer(&self, id: PeerId) -> Option<&Peer> {
        self.peers.get(id)
    }

    fn channel(&self) -> Option<&tl::types::ChannelFull> {
        match &self.raw {
            tl::enums::ChatFull::ChannelFull(channel) => Some(channel),
            _ => None,
        }
    }
}

/// Counts from Telegram should never be negative.
fn to_count(count: Option<i32>) -> Option<usize> {
    count.map(|count| count.max(0) as usize)
}
