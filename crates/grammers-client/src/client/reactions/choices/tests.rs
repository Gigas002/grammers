// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server::raw::{self, channel, full_channel, supergroup};
use crate::test_server::{self, SELF_ID};

fn emoji(emoji: &str) -> ReactionKind {
    ReactionKind::Emoji(emoji.to_owned())
}

fn emojis(emojis: &str) -> Vec<ReactionKind> {
    emojis.split(' ').map(emoji).collect()
}

const CUSTOM: ReactionKind = ReactionKind::CustomEmoji(1);
const OTHER_CUSTOM: ReactionKind = ReactionKind::CustomEmoji(2);

fn lists(is_premium: bool) -> ReactionLists {
    ReactionLists {
        me: PeerId::user_unchecked(SELF_ID),
        is_premium,
        active: emojis("👍 ❤ 🔥 🎉"),
        top: vec![emoji("🔥"), CUSTOM, emoji("👍")],
        recent: vec![OTHER_CUSTOM, emoji("👍"), emoji("🎉")],
        default_tags: emojis("⭐ 👍"),
        used_tags: vec![CUSTOM, emoji("❤")],
    }
}

fn used(reactions: &[ReactionKind]) -> tl::types::MessageReactions {
    tl::types::MessageReactions {
        min: false,
        can_see_list: false,
        reactions_as_tags: false,
        results: reactions
            .iter()
            .map(|reaction| {
                tl::types::ReactionCount {
                    chosen_order: None,
                    reaction: reaction.clone().into_raw(),
                    count: 1,
                }
                .into()
            })
            .collect(),
        recent_reactions: None,
        top_reactors: None,
    }
}

/// The reactions of a list, and whether each one needs Telegram Premium.
fn plain(choices: &[ReactionChoice]) -> Vec<(ReactionKind, bool)> {
    choices
        .iter()
        .map(|choice| (choice.reaction.clone(), choice.needs_premium))
        .collect()
}

fn free(reactions: &[ReactionKind]) -> Vec<(ReactionKind, bool)> {
    reactions.iter().map(|it| (it.clone(), false)).collect()
}

#[test]
fn each_reaction_is_in_one_list() {
    let choices = lists(true).choose(Allowed::EVERYTHING, None, 11, false);
    let top = [emoji("🔥"), CUSTOM, emoji("👍")];
    assert_eq!(plain(&choices.top), free(&top));
    assert_eq!(plain(&choices.recent), free(&[OTHER_CUSTOM, emoji("🎉")]));
    assert_eq!(plain(&choices.other), free(&[emoji("❤")]));
    assert!(choices.any_custom_emoji && !choices.are_tags);
    assert!(choices.can_add(&ReactionKind::CustomEmoji(3)));
    assert!(!choices.can_add(&ReactionKind::Paid));

    // Custom emoji need Telegram Premium, unless the message already has them.
    let lists = lists(false);
    let choices = lists.choose(Allowed::EVERYTHING, Some(&used(&[CUSTOM])), 11, false);
    assert!(choices.can_add(&CUSTOM));
    assert!(!choices.can_add(&OTHER_CUSTOM));
    assert_eq!(plain(&choices.recent)[0], (OTHER_CUSTOM, true));
}

#[test]
fn some_reactions_are_allowed() {
    let some = Allowed {
        some: vec![emoji("🎉"), OTHER_CUSTOM, emoji("👍")],
        paid: true,
        ..Allowed::default()
    };
    // One that is used can be added again, but not if it doesn't exist anymore.
    let used = used(&[emoji("❤"), emoji("💀")]);
    let lists = lists(false);
    let choices = lists.choose(some.clone(), Some(&used), 3, false);
    assert_eq!(
        plain(&choices.top),
        free(&[ReactionKind::Paid, emoji("👍")])
    );
    assert_eq!(plain(&choices.recent), free(&[OTHER_CUSTOM, emoji("🎉")]));
    assert_eq!(plain(&choices.other), free(&[emoji("❤")]));

    // There are too many different ones to add another, except for paid ones.
    let choices = lists.choose(some, Some(&used), 2, false);
    assert_eq!(plain(&choices.top), free(&[ReactionKind::Paid]));
    assert!(choices.recent.is_empty());
    assert_eq!(plain(&choices.other), free(&[emoji("❤")]));
    let choices = lists.choose(Allowed::EVERYTHING, Some(&used), 2, false);
    assert!(!choices.any_custom_emoji);
    assert_eq!(plain(&choices.other), free(&[emoji("❤")]));
    assert!(choices.top.is_empty() && choices.recent.is_empty());
}

#[test]
fn saved_messages_have_tags() {
    let choices = lists(true).choose(Allowed::EVERYTHING, None, 11, true);
    let top = [CUSTOM, emoji("❤"), emoji("⭐"), emoji("👍"), emoji("🔥")];
    assert_eq!(plain(&choices.top), free(&top));
    assert!(choices.recent.is_empty() && choices.are_tags);
    assert_eq!(plain(&choices.other), free(&[emoji("🎉")]));

    let choices = lists(false).choose(Allowed::EVERYTHING, None, 11, true);
    let tags = [(emoji("⭐"), true), (emoji("👍"), true)];
    assert_eq!(plain(&choices.top), tags);
    assert!(choices.recent.is_empty() && choices.other.is_empty() && !choices.any_custom_emoji);
    assert!(!choices.can_add(&emoji("👍")));

    // Messages from before there were tags.
    let mut reactions = used(&[emoji("👍")]);
    let lists = lists(false);
    let choices = lists.choose(Allowed::EVERYTHING, Some(&reactions), 11, true);
    assert!(!choices.are_tags && choices.can_add(&emoji("❤")));
    reactions.reactions_as_tags = true;
    let choices = lists.choose(Allowed::EVERYTHING, Some(&reactions), 11, true);
    assert!(choices.are_tags);
}

const NO_REACTIONS: i64 = 10;
const POSTS: i64 = 11;
const LIMITED: i64 = 12;
const RESTRICTED: i64 = 13;
const BOOSTED: i64 = 14;
const RESTRICTED_YOU: i64 = 15;
const GUEST: i64 = 16;
const DISCUSSION: i64 = 17;
const ANONYMOUS: i64 = 18;
const ANONYMOUS_OTHER: i64 = 19;
const ANONYMOUS_OWNER: i64 = 20;
const RESTRICTED_ADMIN: i64 = 21;

fn no_reactions() -> Option<tl::enums::ChatBannedRights> {
    let mut rights = tl::types::ChatBannedRights::from_bytes(&[0; 8]).unwrap();
    rights.send_reactions = true;
    Some(rights.into())
}

fn admin(anonymous: bool) -> Option<tl::enums::ChatAdminRights> {
    let mut rights = tl::types::ChatAdminRights::from_bytes(&[0; 4]).unwrap();
    rights.anonymous = anonymous;
    Some(rights.into())
}

fn all(allow_custom: bool) -> Option<tl::enums::ChatReactions> {
    Some(tl::types::ChatReactionsAll { allow_custom }.into())
}

/// Chats where each rule applies.
fn chat(id: i64) -> (tl::enums::Chat, tl::types::ChannelFull) {
    let mut group = supergroup(id);
    let mut full = full_channel(id);
    full.available_reactions = all(true);
    match id {
        NO_REACTIONS => full.available_reactions = None,
        POSTS => {
            full.paid_reactions_available = true;
            return (channel(id), full);
        }
        LIMITED => full.reactions_limit = Some(1),
        RESTRICTED => group.default_banned_rights = no_reactions(),
        BOOSTED => {
            group.default_banned_rights = no_reactions();
            (full.boosts_applied, full.boosts_unrestrict) = (Some(2), Some(2));
        }
        RESTRICTED_YOU => {
            group.banned_rights = no_reactions();
            (full.boosts_applied, full.boosts_unrestrict) = (Some(2), Some(2));
        }
        GUEST => group.left = true,
        DISCUSSION => {
            (group.left, group.has_link) = (true, true);
            full.available_reactions = None;
        }
        ANONYMOUS => group.admin_rights = admin(true),
        ANONYMOUS_OTHER => {
            group.admin_rights = admin(true);
            let channel_id = POSTS;
            full.default_send_as = Some(tl::types::PeerChannel { channel_id }.into());
        }
        ANONYMOUS_OWNER => (group.creator, group.admin_rights) = (true, admin(true)),
        RESTRICTED_ADMIN => {
            (group.admin_rights, group.default_banned_rights) = (admin(false), no_reactions());
        }
        _ => {}
    }
    (group.into(), full)
}

async fn client() -> Client {
    test_server::client(|_, request| {
        let request = tl::functions::channels::GetFullChannel::from_boxed_bytes(request);
        let tl::enums::InputChannel::Channel(channel) = request.unwrap().channel else {
            panic!("unexpected channel")
        };
        let (chat, full) = chat(channel.channel_id);
        let full: tl::enums::messages::ChatFull = tl::types::messages::ChatFull {
            full_chat: full.into(),
            chats: vec![chat],
            users: Vec::new(),
        }
        .into();
        Ok(full.to_bytes())
    })
    .await
}

async fn message(client: &Client, raw: impl Into<tl::enums::Message>, chats: &[i64]) -> Message {
    let chats = chats.iter().map(|&id| chat(id).0).collect();
    let peers = client.build_peer_map(Vec::new(), chats).await;
    Message::from_raw(client, raw.into(), None, peers)
}

#[tokio::test]
async fn chats_have_rules() {
    use ReactionsUnavailable::{AnonymousAdmin, Guest, Restricted};

    let client = client().await;
    let lists = lists(false);
    let cases = [
        (NO_REACTIONS, None, false),
        (POSTS, None, true),
        (LIMITED, None, false),
        (RESTRICTED, Some(Restricted), false),
        (BOOSTED, None, true),
        (RESTRICTED_YOU, Some(Restricted), false),
        (GUEST, Some(Guest), false),
        (ANONYMOUS, Some(AnonymousAdmin), false),
        (ANONYMOUS_OTHER, None, true),
        (ANONYMOUS_OWNER, None, true),
        (RESTRICTED_ADMIN, None, true),
    ];
    for (id, reason, can_react) in cases {
        let mut raw = raw::message(1, PeerId::channel_unchecked(id));
        raw.reactions = Some(used(&[emoji("❤")]).into());
        let message = message(&client, raw, &[id]).await;
        let choices = client.reactions_for(&message, &lists).await.unwrap();
        assert_eq!(choices.unavailable, reason, "{id}");
        assert_eq!(choices.can_add(&emoji("👍")), can_react, "{id}");
        assert_eq!(choices.can_add(&emoji("❤")), can_react || id == LIMITED);
        // Channels have paid ones, and custom emoji only if they choose them.
        assert_eq!(choices.can_add(&ReactionKind::Paid), id == POSTS);
        assert_eq!(choices.any_custom_emoji, can_react && id != POSTS);
    }
}

#[tokio::test]
async fn discussed_posts_follow_their_channel() {
    let client = client().await;
    let lists = lists(false);
    let mut raw = raw::message(1, PeerId::channel_unchecked(DISCUSSION));
    let comment = message(&client, raw.clone(), &[DISCUSSION]).await;
    let choices = client.reactions_for(&comment, &lists).await.unwrap();
    assert_eq!(choices, ReactionChoices::default());

    let mut header = tl::types::MessageFwdHeader::from_bytes(&[0; 8]).unwrap();
    header.saved_from_peer = Some(tl::types::PeerChannel { channel_id: POSTS }.into());
    header.saved_from_msg_id = Some(5);
    raw.fwd_from = Some(header.into());
    let post = message(&client, raw.clone(), &[DISCUSSION, POSTS]).await;
    let choices = client.reactions_for(&post, &lists).await.unwrap();
    assert!(choices.can_add(&emoji("👍")) && choices.can_add(&ReactionKind::Paid));

    // It's the forwarded message of someone, who isn't the channel.
    raw.from_id = Some(tl::types::PeerUser { user_id: 1 }.into());
    let forwarded = message(&client, raw, &[DISCUSSION, POSTS]).await;
    let choices = client.reactions_for(&forwarded, &lists).await.unwrap();
    assert_eq!(choices, ReactionChoices::default());
}

#[tokio::test]
async fn some_service_messages_have_reactions() {
    let client = client().await;
    let lists = lists(false);
    for reactions_are_possible in [true, false] {
        let raw = tl::types::MessageService {
            out: false,
            mentioned: false,
            media_unread: false,
            reactions_are_possible,
            silent: false,
            post: false,
            legacy: false,
            id: 1,
            from_id: None,
            peer_id: tl::types::PeerUser { user_id: 1 }.into(),
            saved_peer_id: None,
            reply_to: None,
            date: 0,
            action: tl::enums::MessageAction::PinMessage,
            reactions: None,
            ttl_period: None,
        };
        let message = message(&client, raw, &[]).await;
        let choices = client.reactions_for(&message, &lists).await.unwrap();
        assert_eq!(choices.can_add(&emoji("👍")), reactions_are_possible);
    }
}

#[tokio::test]
async fn lists_are_fetched() {
    let client = test_server::client(|_, request| {
        use tl::functions::{messages, users};

        let reactions = |reactions: Vec<ReactionKind>| {
            let list = tl::types::messages::Reactions {
                hash: 1,
                reactions: reactions.into_iter().map(ReactionKind::into_raw).collect(),
            };
            Ok(tl::enums::messages::Reactions::from(list).to_bytes())
        };
        let expected = lists(true);
        if users::GetUsers::from_boxed_bytes(request).is_ok() {
            let tl::enums::User::User(mut me) = raw::user(SELF_ID) else {
                unreachable!()
            };
            me.premium = true;
            Ok(vec![tl::enums::User::from(me)].to_bytes())
        } else if messages::GetAvailableReactions::from_boxed_bytes(request).is_ok() {
            let document = tl::enums::Document::from(tl::types::DocumentEmpty { id: 0 });
            let reaction = |(emoji, inactive): (&str, bool)| {
                tl::types::AvailableReaction {
                    inactive,
                    premium: false,
                    reaction: emoji.to_owned(),
                    title: String::new(),
                    static_icon: document.clone(),
                    appear_animation: document.clone(),
                    select_animation: document.clone(),
                    activate_animation: document.clone(),
                    effect_animation: document.clone(),
                    around_animation: None,
                    center_icon: None,
                }
                .into()
            };
            let reactions = [("👍", false), ("💀", true), ("❤", false)]
                .into_iter()
                .chain([("🔥", false), ("🎉", false)]);
            let list = tl::types::messages::AvailableReactions {
                hash: 1,
                reactions: reactions.map(reaction).collect(),
            };
            Ok(tl::enums::messages::AvailableReactions::from(list).to_bytes())
        } else if messages::GetTopReactions::from_boxed_bytes(request).is_ok() {
            reactions(expected.top)
        } else if messages::GetRecentReactions::from_boxed_bytes(request).is_ok() {
            reactions(expected.recent)
        } else if messages::GetDefaultTagReactions::from_boxed_bytes(request).is_ok() {
            reactions(expected.default_tags)
        } else {
            messages::GetSavedReactionTags::from_boxed_bytes(request).unwrap();
            let tag = |reaction: ReactionKind| {
                tl::types::SavedReactionTag {
                    reaction: reaction.into_raw(),
                    title: None,
                    count: 1,
                }
                .into()
            };
            let list = tl::types::messages::SavedReactionTags {
                tags: expected.used_tags.into_iter().map(tag).collect(),
                hash: 1,
            };
            Ok(tl::enums::messages::SavedReactionTags::from(list).to_bytes())
        }
    })
    .await;
    assert_eq!(client.reaction_lists().await.unwrap(), lists(true));
}
