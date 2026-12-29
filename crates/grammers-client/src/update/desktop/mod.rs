// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in typed decoder for Telegram desktop state-sync updates (`desktop-updates` feature).
//!
//! Covers drafts, dialog pins, folder peers, inbox/outbox read state, unread marks,
//! notification settings, peer blocks, user online status, typing indicators, message
//! reactions, pinned messages, unconfirmed authorizations, chat/channel metadata changes,
//! and forum topic pin updates.

use grammers_session::types::PeerId;
use grammers_tl_types as tl;

#[cfg(test)]
mod tests;

/// Target scope of a notification-settings update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyTarget {
    /// Specific peer (user, basic group, or channel).
    Peer(PeerId),
    /// Global default for all private chats.
    Users,
    /// Global default for all basic groups.
    Chats,
    /// Global default for all broadcast channels.
    Broadcasts,
    /// Forum topic inside a peer.
    ForumTopic { peer: PeerId, top_msg_id: i32 },
    /// Telegram Community notification scope.
    Community(i64),
}

/// Dialog list entry referenced by pin/unread updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogTarget {
    /// Direct dialog peer.
    Peer(PeerId),
    /// Dialog folder id (e.g. `1` for Archive).
    Folder(i32),
    /// Telegram Community id.
    Community(i64),
}

/// Typed desktop state-sync event decoded from [`tl::enums::Update`].
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopUpdate {
    /// Cloud draft saved or cleared for a chat or forum topic (`UpdateDraftMessage`).
    DraftMessage {
        peer: PeerId,
        top_msg_id: Option<i32>,
        text: Option<String>,
        reply_to_msg_id: Option<i32>,
        date: Option<i32>,
    },
    /// A dialog or folder was pinned or unpinned (`UpdateDialogPinned`).
    DialogPinned {
        target: DialogTarget,
        folder_id: Option<i32>,
        pinned: bool,
    },
    /// Pinned dialog order changed (`UpdatePinnedDialogs`).
    PinnedDialogs {
        folder_id: Option<i32>,
        order: Option<Vec<DialogTarget>>,
    },
    /// One or more peers moved between folders such as Main / Archive (`UpdateFolderPeers`).
    FolderPeers {
        /// Pairs of `(peer, folder_id)`.
        peers: Vec<(PeerId, i32)>,
    },
    /// Incoming messages up to `max_id` were read (`UpdateReadHistoryInbox`, `UpdateReadChannelInbox`).
    ReadHistoryInbox {
        peer: PeerId,
        max_id: i32,
        still_unread_count: i32,
        folder_id: Option<i32>,
        top_msg_id: Option<i32>,
    },
    /// Outgoing messages up to `max_id` were read by the peer (`UpdateReadHistoryOutbox`, `UpdateReadChannelOutbox`).
    ReadHistoryOutbox { peer: PeerId, max_id: i32 },
    /// Manual unread mark toggled on a dialog (`UpdateDialogUnreadMark`).
    DialogUnreadMark { target: DialogTarget, unread: bool },
    /// Notification settings changed for a peer, topic, or global scope (`UpdateNotifySettings`).
    NotifySettings {
        target: NotifyTarget,
        mute_until: Option<i32>,
        silent: Option<bool>,
        show_previews: Option<bool>,
    },
    /// A peer was blocked or unblocked (`UpdatePeerBlocked`).
    PeerBlocked {
        peer: PeerId,
        blocked: bool,
        blocked_my_stories_from: bool,
    },
    /// A user's online/last-seen status changed (`UpdateUserStatus`).
    UserStatus {
        user_id: i64,
        status: tl::enums::UserStatus,
    },
    /// A user is typing or performing an activity (`UpdateUserTyping`, `UpdateChatUserTyping`, `UpdateChannelUserTyping`).
    UserTyping {
        peer: PeerId,
        from: PeerId,
        top_msg_id: Option<i32>,
        action: tl::enums::SendMessageAction,
    },
    /// Reactions on a message were updated (`UpdateMessageReactions`).
    MessageReactions {
        peer: PeerId,
        msg_id: i32,
        top_msg_id: Option<i32>,
        reactions: tl::types::MessageReactions,
    },
    /// Messages were pinned or unpinned in a chat or channel (`UpdatePinnedMessages`, `UpdatePinnedChannelMessages`).
    PinnedMessages {
        peer: PeerId,
        pinned: bool,
        messages: Vec<i32>,
    },
    /// A new login session appeared (possibly unconfirmed) (`UpdateNewAuthorization`).
    NewAuthorization {
        hash: i64,
        unconfirmed: bool,
        date: Option<i32>,
        device: Option<String>,
        location: Option<String>,
    },
    /// Chat, channel, or user profile metadata changed (`UpdateChat`, `UpdateChannel`, `UpdateUserName`).
    ChatMetaChanged { peer: PeerId },
    /// A forum topic was pinned or unpinned (`UpdatePinnedForumTopic`).
    PinnedForumTopic {
        peer: PeerId,
        topic_id: i32,
        pinned: bool,
    },
    /// Pinned forum topic ordering changed (`UpdatePinnedForumTopics`).
    PinnedForumTopics {
        peer: PeerId,
        order: Option<Vec<i32>>,
    },
}

fn peer_id_from_tl(peer: &tl::enums::Peer) -> PeerId {
    match peer {
        tl::enums::Peer::User(u) => PeerId::user_unchecked(u.user_id),
        tl::enums::Peer::Chat(c) => PeerId::chat_unchecked(c.chat_id),
        tl::enums::Peer::Channel(c) => PeerId::channel_unchecked(c.channel_id),
    }
}

fn dialog_target_from_tl(peer: &tl::enums::DialogPeer) -> DialogTarget {
    match peer {
        tl::enums::DialogPeer::Peer(p) => DialogTarget::Peer(peer_id_from_tl(&p.peer)),
        tl::enums::DialogPeer::Folder(f) => DialogTarget::Folder(f.folder_id),
        tl::enums::DialogPeer::Community(c) => DialogTarget::Community(c.community_id),
    }
}

fn notify_target_from_tl(peer: &tl::enums::NotifyPeer) -> NotifyTarget {
    match peer {
        tl::enums::NotifyPeer::Peer(p) => NotifyTarget::Peer(peer_id_from_tl(&p.peer)),
        tl::enums::NotifyPeer::NotifyUsers => NotifyTarget::Users,
        tl::enums::NotifyPeer::NotifyChats => NotifyTarget::Chats,
        tl::enums::NotifyPeer::NotifyBroadcasts => NotifyTarget::Broadcasts,
        tl::enums::NotifyPeer::NotifyForumTopic(t) => NotifyTarget::ForumTopic {
            peer: peer_id_from_tl(&t.peer),
            top_msg_id: t.top_msg_id,
        },
        tl::enums::NotifyPeer::NotifyCommunity(c) => NotifyTarget::Community(c.community_id),
    }
}

impl DesktopUpdate {
    /// Decodes a raw [`tl::enums::Update`] into a typed [`DesktopUpdate`] when it belongs
    /// to one of the supported desktop state-sync update families.
    pub fn from_raw(raw: &tl::enums::Update) -> Option<Self> {
        match raw {
            tl::enums::Update::DraftMessage(u) => {
                let (text, reply_to_msg_id, date) = match &u.draft {
                    tl::enums::DraftMessage::Empty(_) => (None, None, None),
                    tl::enums::DraftMessage::Message(d) => {
                        let reply_id = d.reply_to.as_ref().and_then(|r| match r {
                            tl::enums::InputReplyTo::Message(m) => Some(m.reply_to_msg_id),
                            _ => None,
                        });
                        (Some(d.message.clone()), reply_id, Some(d.date))
                    }
                };
                Some(Self::DraftMessage {
                    peer: peer_id_from_tl(&u.peer),
                    top_msg_id: u.top_msg_id,
                    text,
                    reply_to_msg_id,
                    date,
                })
            }
            tl::enums::Update::DialogPinned(u) => Some(Self::DialogPinned {
                target: dialog_target_from_tl(&u.peer),
                folder_id: u.folder_id,
                pinned: u.pinned,
            }),
            tl::enums::Update::PinnedDialogs(u) => Some(Self::PinnedDialogs {
                folder_id: u.folder_id,
                order: u
                    .order
                    .as_ref()
                    .map(|list| list.iter().map(dialog_target_from_tl).collect()),
            }),
            tl::enums::Update::FolderPeers(u) => Some(Self::FolderPeers {
                peers: u
                    .folder_peers
                    .iter()
                    .map(|fp| {
                        let tl::enums::FolderPeer::Peer(fp) = fp;
                        (peer_id_from_tl(&fp.peer), fp.folder_id)
                    })
                    .collect(),
            }),
            tl::enums::Update::ReadHistoryInbox(u) => Some(Self::ReadHistoryInbox {
                peer: peer_id_from_tl(&u.peer),
                max_id: u.max_id,
                still_unread_count: u.still_unread_count,
                folder_id: u.folder_id,
                top_msg_id: u.top_msg_id,
            }),
            tl::enums::Update::ReadChannelInbox(u) => Some(Self::ReadHistoryInbox {
                peer: PeerId::channel_unchecked(u.channel_id),
                max_id: u.max_id,
                still_unread_count: u.still_unread_count,
                folder_id: u.folder_id,
                top_msg_id: None,
            }),
            tl::enums::Update::ReadHistoryOutbox(u) => Some(Self::ReadHistoryOutbox {
                peer: peer_id_from_tl(&u.peer),
                max_id: u.max_id,
            }),
            tl::enums::Update::ReadChannelOutbox(u) => Some(Self::ReadHistoryOutbox {
                peer: PeerId::channel_unchecked(u.channel_id),
                max_id: u.max_id,
            }),
            tl::enums::Update::DialogUnreadMark(u) => Some(Self::DialogUnreadMark {
                target: dialog_target_from_tl(&u.peer),
                unread: u.unread,
            }),
            tl::enums::Update::NotifySettings(u) => {
                let tl::enums::PeerNotifySettings::Settings(settings) = &u.notify_settings;
                Some(Self::NotifySettings {
                    target: notify_target_from_tl(&u.peer),
                    mute_until: settings.mute_until,
                    silent: settings.silent,
                    show_previews: settings.show_previews,
                })
            }
            tl::enums::Update::PeerBlocked(u) => Some(Self::PeerBlocked {
                peer: peer_id_from_tl(&u.peer_id),
                blocked: u.blocked,
                blocked_my_stories_from: u.blocked_my_stories_from,
            }),
            tl::enums::Update::UserStatus(u) => Some(Self::UserStatus {
                user_id: u.user_id,
                status: u.status.clone(),
            }),
            tl::enums::Update::UserTyping(u) => {
                let peer = PeerId::user_unchecked(u.user_id);
                Some(Self::UserTyping {
                    peer,
                    from: peer,
                    top_msg_id: u.top_msg_id,
                    action: u.action.clone(),
                })
            }
            tl::enums::Update::ChatUserTyping(u) => Some(Self::UserTyping {
                peer: PeerId::chat_unchecked(u.chat_id),
                from: peer_id_from_tl(&u.from_id),
                top_msg_id: None,
                action: u.action.clone(),
            }),
            tl::enums::Update::ChannelUserTyping(u) => Some(Self::UserTyping {
                peer: PeerId::channel_unchecked(u.channel_id),
                from: peer_id_from_tl(&u.from_id),
                top_msg_id: u.top_msg_id,
                action: u.action.clone(),
            }),
            tl::enums::Update::MessageReactions(u) => {
                let tl::enums::MessageReactions::Reactions(reactions) = &u.reactions;
                Some(Self::MessageReactions {
                    peer: peer_id_from_tl(&u.peer),
                    msg_id: u.msg_id,
                    top_msg_id: u.top_msg_id,
                    reactions: reactions.clone(),
                })
            }
            tl::enums::Update::PinnedMessages(u) => Some(Self::PinnedMessages {
                peer: peer_id_from_tl(&u.peer),
                pinned: u.pinned,
                messages: u.messages.clone(),
            }),
            tl::enums::Update::PinnedChannelMessages(u) => Some(Self::PinnedMessages {
                peer: PeerId::channel_unchecked(u.channel_id),
                pinned: u.pinned,
                messages: u.messages.clone(),
            }),
            tl::enums::Update::NewAuthorization(u) => Some(Self::NewAuthorization {
                hash: u.hash,
                unconfirmed: u.unconfirmed,
                date: u.date,
                device: u.device.clone(),
                location: u.location.clone(),
            }),
            tl::enums::Update::Chat(u) => Some(Self::ChatMetaChanged {
                peer: PeerId::chat_unchecked(u.chat_id),
            }),
            tl::enums::Update::Channel(u) => Some(Self::ChatMetaChanged {
                peer: PeerId::channel_unchecked(u.channel_id),
            }),
            tl::enums::Update::UserName(u) => Some(Self::ChatMetaChanged {
                peer: PeerId::user_unchecked(u.user_id),
            }),
            tl::enums::Update::PinnedForumTopic(u) => Some(Self::PinnedForumTopic {
                peer: peer_id_from_tl(&u.peer),
                topic_id: u.topic_id,
                pinned: u.pinned,
            }),
            tl::enums::Update::PinnedForumTopics(u) => Some(Self::PinnedForumTopics {
                peer: peer_id_from_tl(&u.peer),
                order: u.order.clone(),
            }),
            _ => None,
        }
    }
}
