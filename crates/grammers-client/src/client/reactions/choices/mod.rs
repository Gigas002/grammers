// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! The reactions that can be added to a message.

use std::collections::HashSet;

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerKind};
use grammers_tl_types as tl;

use super::{ChatAvailableReactions, ReactionKind};
use crate::Client;
use crate::message::Message;
use crate::peer::{FullChat, Peer};

#[cfg(test)]
mod tests;

/// How many different reactions a message has at most, unless its chat has a lower limit.
const MAX_DIFFERENT: usize = 11;

/// How many of the most used and of the last used reactions are asked for, as other apps do.
const TOP_LIMIT: i32 = 200;
const RECENT_LIMIT: i32 = 100;

/// All reactions, and those that you use, from [`Client::reaction_lists`].
///
/// It's the same for every message, so it should be kept instead of fetching it each time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionLists {
    me: PeerId,
    is_premium: bool,
    active: Vec<ReactionKind>,
    top: Vec<ReactionKind>,
    recent: Vec<ReactionKind>,
    default_tags: Vec<ReactionKind>,
    used_tags: Vec<ReactionKind>,
}

/// The reactions that you can add to a message, from [`Client::reactions_for`].
///
/// Each one is only in one of the lists, which are in the order to show them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionChoices {
    /// Those that you use the most, or that are the most popular.
    pub top: Vec<ReactionChoice>,
    /// The last ones that you used.
    pub recent: Vec<ReactionChoice>,
    /// The rest.
    pub other: Vec<ReactionChoice>,
    /// Whether every other custom emoji can be added too, which needs Telegram Premium.
    pub any_custom_emoji: bool,
    /// Whether they are the tags of a saved message.
    pub are_tags: bool,
    /// Why you can't react, if others can.
    pub unavailable: Option<ReactionsUnavailable>,
    is_premium: bool,
}

/// A reaction that can be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionChoice {
    pub reaction: ReactionKind,
    /// Whether you have to get Telegram Premium first.
    pub needs_premium: bool,
}

/// Why you can't react in a chat where others can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionsUnavailable {
    /// You have to join the group first.
    Guest,
    /// You are an anonymous administrator, and only the owner can react as the group.
    ///
    /// It's possible again after choosing to send messages as someone else.
    AnonymousAdmin,
    /// The group, or an administrator, doesn't let you.
    Restricted,
}

impl ReactionChoices {
    /// Whether the reaction can be added.
    pub fn can_add(&self, reaction: &ReactionKind) -> bool {
        let is_custom = matches!(reaction, ReactionKind::CustomEmoji(_));
        (is_custom && self.any_custom_emoji && self.is_premium)
            || [&self.top, &self.recent, &self.other]
                .into_iter()
                .flatten()
                .any(|choice| choice.reaction == *reaction && !choice.needs_premium)
    }
}

/// What can be added to a message, before it's sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Allowed {
    /// All that aren't custom emoji.
    all: bool,
    any_custom_emoji: bool,
    paid: bool,
    /// The only ones, if not all of them are allowed.
    some: Vec<ReactionKind>,
}

impl Allowed {
    const EVERYTHING: Self = Self {
        all: true,
        any_custom_emoji: true,
        paid: false,
        some: Vec::new(),
    };

    fn in_chat(chat: &FullChat, lists: &ReactionLists) -> Self {
        let (reactions, paid) = match &chat.raw {
            tl::enums::ChatFull::Full(chat) => (&chat.available_reactions, false),
            tl::enums::ChatFull::ChannelFull(channel) => (
                &channel.available_reactions,
                channel.paid_reactions_available,
            ),
            tl::enums::ChatFull::CommunityFull(_) => (&None, false),
        };
        let mut allowed = Self {
            paid,
            ..Self::default()
        };
        match reactions.clone().map(ChatAvailableReactions::from) {
            None | Some(ChatAvailableReactions::None) => {}
            Some(ChatAvailableReactions::All { allow_custom }) => {
                allowed.all = true;
                // Only the custom emoji that a channel chooses can be used in it.
                allowed.any_custom_emoji = allow_custom && !matches!(chat.peer(), Peer::Channel(_));
            }
            Some(ChatAvailableReactions::Some(some)) => {
                allowed.some = some;
                allowed.some.retain(|reaction| lists.is_active(reaction));
            }
        }
        allowed
    }

    fn is_empty(&self) -> bool {
        !self.all && !self.any_custom_emoji && !self.paid && self.some.is_empty()
    }
}

impl ReactionLists {
    /// Telegram stops some reactions, which aren't removed from the settings of chats.
    fn is_active(&self, reaction: &ReactionKind) -> bool {
        !matches!(reaction, ReactionKind::Emoji(_)) || self.active.contains(reaction)
    }

    /// The choices when a chat allows some reactions, and the message already has others.
    fn choose(
        &self,
        mut allowed: Allowed,
        used: Option<&tl::types::MessageReactions>,
        limit: usize,
        is_saved: bool,
    ) -> ReactionChoices {
        let are_tags =
            is_saved && used.is_none_or(|used| used.results.is_empty() || used.reactions_as_tags);
        let used = used
            .into_iter()
            .flat_map(|used| &used.results)
            .filter_map(|tl::enums::ReactionCount::Count(count)| {
                ReactionKind::from_raw(count.reaction.clone())
            })
            .collect::<Vec<_>>();
        let different = used.iter().filter(|used| **used != ReactionKind::Paid);
        if different.count() >= limit {
            allowed = Allowed {
                paid: allowed.paid,
                ..Allowed::default()
            };
        }
        if allowed.all {
            allowed.some = match (are_tags, self.is_premium) {
                (true, false) => {
                    allowed.any_custom_emoji = false;
                    self.default_tags.clone()
                }
                (true, true) => [&self.default_tags[..], &self.active].concat(),
                (false, _) => self.active.clone(),
            };
        }
        if allowed.paid {
            allowed.some.push(ReactionKind::Paid);
        }
        // Others can always join in.
        let used = used.into_iter().filter(|used| self.is_active(used));
        allowed.some.extend(used);
        self.sort(&allowed, are_tags)
    }

    fn sort(&self, allowed: &Allowed, are_tags: bool) -> ReactionChoices {
        let some: HashSet<&ReactionKind> = allowed.some.iter().collect();
        let mut added = HashSet::new();
        let mut choose = |lists: &[&[ReactionKind]]| {
            let mut choices = Vec::new();
            for reaction in lists.iter().copied().flatten() {
                let is_custom = matches!(reaction, ReactionKind::CustomEmoji(_));
                let needs_premium = if some.contains(reaction) {
                    are_tags && !self.is_premium
                } else if is_custom && allowed.any_custom_emoji {
                    !self.is_premium
                } else {
                    continue;
                };
                if added.insert(reaction.clone()) {
                    choices.push(ReactionChoice {
                        reaction: reaction.clone(),
                        needs_premium,
                    });
                }
            }
            choices
        };
        let paid = &[ReactionKind::Paid][..];
        let (top, recent) = match (are_tags, self.is_premium) {
            (true, true) => {
                let top = choose(&[paid, &self.used_tags, &self.default_tags, &self.top]);
                (top, Vec::new())
            }
            (true, false) => (choose(&[paid, &self.default_tags]), Vec::new()),
            (false, _) => (choose(&[paid, &self.top]), choose(&[&self.recent])),
        };
        let other = choose(&[&self.active, &allowed.some]);
        ReactionChoices {
            top,
            recent,
            other,
            any_custom_emoji: allowed.any_custom_emoji,
            are_tags,
            unavailable: None,
            is_premium: self.is_premium,
        }
    }
}

/// Why you can't react in a chat, if that's the case.
fn unavailable(chat: &FullChat, me: PeerId) -> Option<ReactionsUnavailable> {
    let Peer::Group(group) = chat.peer() else {
        return None;
    };
    let (is_creator, is_admin, default_rights) = match &group.raw {
        tl::enums::Chat::Chat(group) => (
            group.creator,
            group.admin_rights.is_some(),
            &group.default_banned_rights,
        ),
        // The direct messages of a channel.
        tl::enums::Chat::Channel(group) if group.monoforum => return None,
        tl::enums::Chat::Channel(group) => (
            group.creator,
            group.admin_rights.is_some(),
            &group.default_banned_rights,
        ),
        _ => return Some(ReactionsUnavailable::Restricted),
    };
    if is_creator {
        return None;
    }
    let mut is_restricted = cannot_react(default_rights);
    if let (tl::enums::Chat::Channel(group), tl::enums::ChatFull::ChannelFull(full)) =
        (&group.raw, &chat.raw)
    {
        // Everyone can discuss the posts of a channel.
        if group.left && !is_admin && !group.has_link {
            return Some(ReactionsUnavailable::Guest);
        }
        let sends_as = full.default_send_as.clone().map(PeerId::from);
        if let Some(tl::enums::ChatAdminRights::Rights(rights)) = &group.admin_rights
            && rights.anonymous
            && sends_as.is_none_or(|id| id == me || id == chat.peer().id())
        {
            return Some(ReactionsUnavailable::AnonymousAdmin);
        }
        // Boosting the group enough lifts what is for all members.
        let is_booster = full.boosts_unrestrict.is_some_and(|needed| {
            needed > 0 && full.boosts_applied.is_some_and(|applied| applied >= needed)
        });
        is_restricted = (is_restricted && !is_booster) || cannot_react(&group.banned_rights);
    }
    (is_restricted && !is_admin).then_some(ReactionsUnavailable::Restricted)
}

fn cannot_react(rights: &Option<tl::enums::ChatBannedRights>) -> bool {
    matches!(rights, Some(tl::enums::ChatBannedRights::Rights(rights))
        if rights.send_reactions || rights.view_messages)
}

/// The channel of a post which is in the group where it's discussed, where the rules of the
/// channel are followed.
fn discussed_channel(message: &Message) -> Option<PeerId> {
    let tl::enums::MessageFwdHeader::Header(header) = message.forward_header()?;
    let channel = PeerId::from(header.saved_from_peer?);
    let in_group = matches!(message.peer(), Some(Peer::Group(_)));
    let by_user = message
        .sender_id()
        .is_some_and(|sender| sender.kind() == PeerKind::User);
    (in_group && !by_user && channel.kind() == PeerKind::Channel && channel != message.peer_id())
        .then_some(channel)
}

fn from_list(list: tl::enums::messages::Reactions) -> Vec<ReactionKind> {
    match list {
        tl::enums::messages::Reactions::NotModified => Vec::new(),
        tl::enums::messages::Reactions::Reactions(list) => list
            .reactions
            .into_iter()
            .filter_map(ReactionKind::from_raw)
            .collect(),
    }
}

impl Client {
    /// Fetches all reactions and those that you use, for [`Self::reactions_for`].
    ///
    /// # Errors
    ///
    /// If a request fails, for example because bots don't have these lists.
    pub async fn reaction_lists(&self) -> Result<ReactionLists, InvocationError> {
        let top = tl::functions::messages::GetTopReactions {
            limit: TOP_LIMIT,
            hash: 0,
        };
        let recent = tl::functions::messages::GetRecentReactions {
            limit: RECENT_LIMIT,
            hash: 0,
        };
        let default_tags = tl::functions::messages::GetDefaultTagReactions { hash: 0 };
        let used_tags = tl::functions::messages::GetSavedReactionTags {
            peer: None,
            hash: 0,
        };
        let (me, active, top, recent, default_tags, used_tags) = tokio::try_join!(
            self.get_me(),
            self.available_reactions(),
            self.invoke(&top),
            self.invoke(&recent),
            self.invoke(&default_tags),
            self.invoke(&used_tags),
        )?;
        let used_tags = match used_tags {
            tl::enums::messages::SavedReactionTags::NotModified => Vec::new(),
            tl::enums::messages::SavedReactionTags::Tags(list) => list.tags,
        };
        Ok(ReactionLists {
            me: me.id(),
            is_premium: matches!(&me.raw, tl::enums::User::User(me) if me.premium),
            active: active
                .into_iter()
                .filter(|reaction| !reaction.inactive)
                .map(|reaction| ReactionKind::Emoji(reaction.reaction))
                .collect(),
            top: from_list(top),
            recent: from_list(recent),
            default_tags: from_list(default_tags),
            used_tags: used_tags
                .into_iter()
                .filter_map(|tl::enums::SavedReactionTag::Tag(tag)| {
                    ReactionKind::from_raw(tag.reaction)
                })
                .collect(),
        })
    }

    /// Finds the reactions that you can add to a message, to let someone choose one.
    ///
    /// Without any, reactions are disabled in the chat, or [`ReactionChoices::unavailable`] is the
    /// reason.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(message: grammers_client::message::Message, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    /// let lists = client.reaction_lists().await?; // Only once, and not for each message.
    /// let choices = client.reactions_for(&message, &lists).await?;
    /// for choice in choices.top.iter().take(8) {
    ///     println!("{:?}", choice.reaction);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the chat can't be found, or if the request for its settings fails.
    pub async fn reactions_for(
        &self,
        message: &Message,
        lists: &ReactionLists,
    ) -> Result<ReactionChoices, InvocationError> {
        let used = match &message.raw {
            tl::enums::Message::Message(message) => &message.reactions,
            tl::enums::Message::Service(message) if message.reactions_are_possible => {
                &message.reactions
            }
            _ => return Ok(ReactionChoices::default()),
        };
        let used = used
            .as_ref()
            .map(|tl::enums::MessageReactions::Reactions(used)| used);

        let id = message.peer_id();
        if id.kind() == PeerKind::User {
            let is_saved = id == lists.me;
            return Ok(lists.choose(Allowed::EVERYTHING, used, MAX_DIFFERENT, is_saved));
        }
        let unknown = InvocationError::Dropped("could not find the chat of the message");
        let chat = self
            .full_chat(message.peer_ref().await?.ok_or(unknown)?)
            .await?;
        let discussed = match discussed_channel(message) {
            Some(id) => {
                let unknown = InvocationError::Dropped("could not find the channel of the post");
                let channel = message.peers.get_ref(id).await?.ok_or(unknown)?;
                Some(self.full_chat(channel).await?)
            }
            None => None,
        };
        let rules = discussed.as_ref().unwrap_or(&chat);
        let allowed = Allowed::in_chat(rules, lists);
        if allowed.is_empty() {
            return Ok(ReactionChoices::default());
        }
        if let Some(reason) = unavailable(&chat, lists.me) {
            return Ok(ReactionChoices {
                unavailable: Some(reason),
                ..ReactionChoices::default()
            });
        }
        Ok(lists.choose(allowed, used, different_limit(rules), false))
    }
}

fn different_limit(chat: &FullChat) -> usize {
    let limit = match &chat.raw {
        tl::enums::ChatFull::Full(chat) => chat.reactions_limit,
        tl::enums::ChatFull::ChannelFull(channel) => channel.reactions_limit,
        tl::enums::ChatFull::CommunityFull(_) => None,
    };
    match limit {
        Some(limit @ 1..) => MAX_DIFFERENT.min(limit as usize),
        _ => MAX_DIFFERENT,
    }
}
