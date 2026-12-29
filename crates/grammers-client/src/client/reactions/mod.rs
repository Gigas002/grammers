// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in reaction discovery, per-emoji toggling, and who-reacted listing.

#![cfg(feature = "reactions")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;

mod choices;

pub use choices::{ReactionChoice, ReactionChoices, ReactionLists, ReactionsUnavailable};

/// Typed representation of a Telegram message reaction.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReactionKind {
    /// Standard Unicode emoji reaction (e.g. `"👍"`).
    Emoji(String),
    /// Telegram custom emoji reaction identified by its document ID.
    CustomEmoji(i64),
    /// Telegram Stars paid reaction.
    Paid,
}

impl ReactionKind {
    /// Convert from a raw TL [`tl::enums::Reaction`], returning `None` for `Reaction::Empty`.
    pub fn from_raw(raw: tl::enums::Reaction) -> Option<Self> {
        match raw {
            tl::enums::Reaction::Empty => None,
            tl::enums::Reaction::Emoji(e) => Some(Self::Emoji(e.emoticon)),
            tl::enums::Reaction::CustomEmoji(c) => Some(Self::CustomEmoji(c.document_id)),
            tl::enums::Reaction::Paid => Some(Self::Paid),
        }
    }

    /// Convert into a raw TL [`tl::enums::Reaction`].
    pub fn into_raw(self) -> tl::enums::Reaction {
        match self {
            Self::Emoji(emoticon) => tl::types::ReactionEmoji { emoticon }.into(),
            Self::CustomEmoji(document_id) => tl::types::ReactionCustomEmoji { document_id }.into(),
            Self::Paid => tl::enums::Reaction::Paid,
        }
    }
}

/// An available reaction returned by `messages.getAvailableReactions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableReactionInfo {
    pub reaction: String,
    pub title: String,
    pub inactive: bool,
    pub premium: bool,
}

impl From<tl::enums::AvailableReaction> for AvailableReactionInfo {
    fn from(raw: tl::enums::AvailableReaction) -> Self {
        match raw {
            tl::enums::AvailableReaction::Reaction(r) => Self {
                reaction: r.reaction,
                title: r.title,
                inactive: r.inactive,
                premium: r.premium,
            },
        }
    }
}

/// Which reactions a specific chat allows (`ChatFull.available_reactions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatAvailableReactions {
    /// Reactions are disabled in this chat.
    None,
    /// All standard reactions are allowed (plus custom emoji when `allow_custom` is `true`).
    All { allow_custom: bool },
    /// Only the listed reactions are allowed.
    Some(Vec<ReactionKind>),
}

impl From<tl::enums::ChatReactions> for ChatAvailableReactions {
    fn from(raw: tl::enums::ChatReactions) -> Self {
        match raw {
            tl::enums::ChatReactions::None => Self::None,
            tl::enums::ChatReactions::All(a) => Self::All {
                allow_custom: a.allow_custom,
            },
            tl::enums::ChatReactions::Some(s) => Self::Some(
                s.reactions
                    .into_iter()
                    .filter_map(ReactionKind::from_raw)
                    .collect(),
            ),
        }
    }
}

impl From<ChatAvailableReactions> for tl::enums::ChatReactions {
    fn from(val: ChatAvailableReactions) -> Self {
        match val {
            ChatAvailableReactions::None => tl::enums::ChatReactions::None,
            ChatAvailableReactions::All { allow_custom } => {
                tl::types::ChatReactionsAll { allow_custom }.into()
            }
            ChatAvailableReactions::Some(list) => tl::types::ChatReactionsSome {
                reactions: list.into_iter().map(ReactionKind::into_raw).collect(),
            }
            .into(),
        }
    }
}

/// One peer's reaction entry from `messages.getMessageReactionsList`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagePeerReactionInfo {
    pub peer_id: PeerId,
    pub reaction: ReactionKind,
    pub date: i32,
    pub big: bool,
    pub unread: bool,
    pub my: bool,
}

/// Page of reactions on a message returned by [`Client::message_reactions_list`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageReactionsPage {
    pub count: i32,
    pub reactions: Vec<MessagePeerReactionInfo>,
    pub next_offset: Option<String>,
}

/// Compute the next set of chosen reactions for the current user when adding or removing a single
/// reaction, preserving all other chosen reactions.
pub fn merge_chosen_reactions(
    current: &[ReactionKind],
    target: &ReactionKind,
    add: bool,
) -> Vec<ReactionKind> {
    let mut next: Vec<ReactionKind> = current.iter().filter(|r| *r != target).cloned().collect();
    if add {
        next.push(target.clone());
    }
    next
}

impl Client {
    /// Fetch the global list of available reactions (`messages.getAvailableReactions`).
    pub async fn available_reactions(&self) -> Result<Vec<AvailableReactionInfo>, InvocationError> {
        match self
            .invoke(&tl::functions::messages::GetAvailableReactions { hash: 0 })
            .await?
        {
            tl::enums::messages::AvailableReactions::Reactions(r) => {
                Ok(r.reactions.into_iter().map(Into::into).collect())
            }
            tl::enums::messages::AvailableReactions::NotModified => Ok(Vec::new()),
        }
    }

    /// Add or remove a single reaction on a message while preserving the caller's other chosen
    /// reactions. Returns the updated chosen reaction list sent to Telegram.
    pub async fn toggle_reaction<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        current_chosen: &[ReactionKind],
        target: ReactionKind,
        add: bool,
        big: bool,
    ) -> Result<Vec<ReactionKind>, InvocationError> {
        let updated = merge_chosen_reactions(current_chosen, &target, add);
        let raw_list: Vec<tl::enums::Reaction> = updated
            .iter()
            .cloned()
            .map(ReactionKind::into_raw)
            .collect();

        self.invoke(&tl::functions::messages::SendReaction {
            big,
            add_to_recent: add,
            peer: peer.into().into(),
            msg_id: message_id,
            reaction: Some(raw_list),
        })
        .await?;

        Ok(updated)
    }

    /// List peers who reacted to a message (`messages.getMessageReactionsList`).
    pub async fn message_reactions_list<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        reaction: Option<ReactionKind>,
        offset: Option<String>,
        limit: i32,
    ) -> Result<MessageReactionsPage, InvocationError> {
        let tl::enums::messages::MessageReactionsList::List(list) = self
            .invoke(&tl::functions::messages::GetMessageReactionsList {
                peer: peer.into().into(),
                id: message_id,
                reaction: reaction.map(ReactionKind::into_raw),
                offset,
                limit: limit.clamp(1, 100),
            })
            .await?;

        let _ = self.build_peer_map(list.users, list.chats).await;
        let reactions = list
            .reactions
            .into_iter()
            .filter_map(|entry| {
                let tl::enums::MessagePeerReaction::Reaction(r) = entry;
                let reaction = ReactionKind::from_raw(r.reaction)?;
                Some(MessagePeerReactionInfo {
                    peer_id: r.peer_id.into(),
                    reaction,
                    date: r.date,
                    big: r.big,
                    unread: r.unread,
                    my: r.my,
                })
            })
            .collect();

        Ok(MessageReactionsPage {
            count: list.count,
            reactions,
            next_offset: list.next_offset,
        })
    }
}

#[cfg(test)]
mod tests;
