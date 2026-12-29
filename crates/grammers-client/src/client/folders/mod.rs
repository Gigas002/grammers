// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in chat folders (`DialogFilter`), shareable folder links (`chatlists.*`),
//! archived, pinned and unread chats, and Saved Messages topic dialogs
//! (`messages.getSavedDialogs`).

#![cfg(feature = "folders")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;

mod chat_list;

pub use chat_list::ChatList;

/// A Telegram chat folder (`DialogFilter`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialogFolder {
    pub id: i32,
    pub title: String,
    /// Formatting of the title, such as custom emoji.
    pub title_entities: Vec<tl::enums::MessageEntity>,
    /// Whether the custom emoji in the title are not animated.
    pub title_noanimate: bool,
    pub emoticon: Option<String>,
    pub color: Option<i32>,
    pub is_chatlist: bool,
    /// Whether there are links to share the folder, if it's a chatlist.
    pub has_my_invites: bool,
    pub contacts: bool,
    pub non_contacts: bool,
    pub groups: bool,
    pub broadcasts: bool,
    pub bots: bool,
    pub exclude_muted: bool,
    pub exclude_read: bool,
    pub exclude_archived: bool,
    pub pinned_peers: Vec<tl::enums::InputPeer>,
    pub include_peers: Vec<tl::enums::InputPeer>,
    pub exclude_peers: Vec<tl::enums::InputPeer>,
}

impl DialogFolder {
    /// Decode a raw [`tl::enums::DialogFilter`], returning `None` for the default "All Chats" marker.
    pub fn from_raw(raw: tl::enums::DialogFilter) -> Option<Self> {
        match raw {
            tl::enums::DialogFilter::Default => None,
            tl::enums::DialogFilter::Filter(f) => {
                let tl::enums::TextWithEntities::Entities(t) = f.title;
                Some(Self {
                    id: f.id,
                    title: t.text,
                    title_entities: t.entities,
                    title_noanimate: f.title_noanimate,
                    emoticon: f.emoticon,
                    color: f.color,
                    is_chatlist: false,
                    has_my_invites: false,
                    contacts: f.contacts,
                    non_contacts: f.non_contacts,
                    groups: f.groups,
                    broadcasts: f.broadcasts,
                    bots: f.bots,
                    exclude_muted: f.exclude_muted,
                    exclude_read: f.exclude_read,
                    exclude_archived: f.exclude_archived,
                    pinned_peers: f.pinned_peers,
                    include_peers: f.include_peers,
                    exclude_peers: f.exclude_peers,
                })
            }
            tl::enums::DialogFilter::Chatlist(c) => {
                let tl::enums::TextWithEntities::Entities(t) = c.title;
                Some(Self {
                    id: c.id,
                    title: t.text,
                    title_entities: t.entities,
                    title_noanimate: c.title_noanimate,
                    emoticon: c.emoticon,
                    color: c.color,
                    is_chatlist: true,
                    has_my_invites: c.has_my_invites,
                    contacts: false,
                    non_contacts: false,
                    groups: false,
                    broadcasts: false,
                    bots: false,
                    exclude_muted: false,
                    exclude_read: false,
                    exclude_archived: false,
                    pinned_peers: c.pinned_peers,
                    include_peers: c.include_peers,
                    exclude_peers: Vec::new(),
                })
            }
        }
    }

    /// Encode this folder into a raw [`tl::enums::DialogFilter`].
    pub fn into_raw(self) -> tl::enums::DialogFilter {
        let title = tl::types::TextWithEntities {
            text: self.title,
            entities: self.title_entities,
        }
        .into();

        if self.is_chatlist {
            tl::types::DialogFilterChatlist {
                has_my_invites: self.has_my_invites,
                title_noanimate: self.title_noanimate,
                id: self.id,
                title,
                emoticon: self.emoticon,
                color: self.color,
                pinned_peers: self.pinned_peers,
                include_peers: self.include_peers,
            }
            .into()
        } else {
            tl::types::DialogFilter {
                contacts: self.contacts,
                non_contacts: self.non_contacts,
                groups: self.groups,
                broadcasts: self.broadcasts,
                bots: self.bots,
                exclude_muted: self.exclude_muted,
                exclude_read: self.exclude_read,
                exclude_archived: self.exclude_archived,
                title_noanimate: self.title_noanimate,
                id: self.id,
                title,
                emoticon: self.emoticon,
                color: self.color,
                pinned_peers: self.pinned_peers,
                include_peers: self.include_peers,
                exclude_peers: self.exclude_peers,
            }
            .into()
        }
    }
}

/// Shareable invite link returned by [`Client::export_chatlist_invite`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedChatlistInfo {
    pub title: String,
    pub url: String,
    pub peer_ids: Vec<PeerId>,
}

/// Preview returned by [`Client::check_chatlist_invite`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatlistInviteInfo {
    New {
        title: String,
        emoticon: Option<String>,
        peer_ids: Vec<PeerId>,
    },
    AlreadyJoined {
        filter_id: i32,
        missing_peer_ids: Vec<PeerId>,
        already_peer_ids: Vec<PeerId>,
    },
}

/// One dialog inside Saved Messages (`messages.getSavedDialogs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedDialogSummary {
    pub peer_id: PeerId,
    pub top_message: i32,
    pub pinned: bool,
}

impl From<tl::enums::SavedDialog> for SavedDialogSummary {
    fn from(raw: tl::enums::SavedDialog) -> Self {
        match raw {
            tl::enums::SavedDialog::Dialog(d) => Self {
                peer_id: d.peer.into(),
                top_message: d.top_message,
                pinned: d.pinned,
            },
            tl::enums::SavedDialog::MonoForumDialog(d) => Self {
                peer_id: d.peer.into(),
                top_message: d.top_message,
                pinned: false,
            },
        }
    }
}

impl Client {
    /// Fetch all configured chat folders (`messages.getDialogFilters`).
    pub async fn dialog_folders(&self) -> Result<Vec<DialogFolder>, InvocationError> {
        let tl::enums::messages::DialogFilters::Filters(res) = self
            .invoke(&tl::functions::messages::GetDialogFilters {})
            .await?;
        Ok(res
            .filters
            .into_iter()
            .filter_map(DialogFolder::from_raw)
            .collect())
    }

    /// Create or update a chat folder (`messages.updateDialogFilter`).
    pub async fn update_dialog_folder(
        &self,
        folder: DialogFolder,
    ) -> Result<bool, InvocationError> {
        let id = folder.id;
        self.invoke(&tl::functions::messages::UpdateDialogFilter {
            id,
            filter: Some(folder.into_raw()),
        })
        .await
    }

    /// Delete a chat folder by its `id` (`messages.updateDialogFilter` with `filter: None`).
    pub async fn delete_dialog_folder(&self, id: i32) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::messages::UpdateDialogFilter { id, filter: None })
            .await
    }

    /// Reorder chat folders (`messages.updateDialogFiltersOrder`).
    pub async fn reorder_dialog_folders(&self, order: &[i32]) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::messages::UpdateDialogFiltersOrder {
            order: order.to_vec(),
        })
        .await
    }

    /// Export a shareable folder invite link (`chatlists.exportChatlistInvite`).
    pub async fn export_chatlist_invite(
        &self,
        filter_id: i32,
        title: &str,
        peers: Vec<PeerRef>,
    ) -> Result<ExportedChatlistInfo, InvocationError> {
        let tl::enums::chatlists::ExportedChatlistInvite::Invite(res) = self
            .invoke(&tl::functions::chatlists::ExportChatlistInvite {
                chatlist: tl::types::InputChatlistDialogFilter { filter_id }.into(),
                title: title.to_string(),
                peers: peers.into_iter().map(Into::into).collect(),
            })
            .await?;
        let tl::enums::ExportedChatlistInvite::Invite(inv) = res.invite;
        Ok(ExportedChatlistInfo {
            title: inv.title,
            url: inv.url,
            peer_ids: inv.peers.into_iter().map(Into::into).collect(),
        })
    }

    /// Inspect a shareable folder invite by slug (`chatlists.checkChatlistInvite`).
    pub async fn check_chatlist_invite(
        &self,
        slug: &str,
    ) -> Result<ChatlistInviteInfo, InvocationError> {
        match self
            .invoke(&tl::functions::chatlists::CheckChatlistInvite {
                slug: slug.to_string(),
            })
            .await?
        {
            tl::enums::chatlists::ChatlistInvite::Invite(inv) => {
                let _ = self.build_peer_map(inv.users, inv.chats).await;
                let tl::enums::TextWithEntities::Entities(t) = inv.title;
                Ok(ChatlistInviteInfo::New {
                    title: t.text,
                    emoticon: inv.emoticon,
                    peer_ids: inv.peers.into_iter().map(Into::into).collect(),
                })
            }
            tl::enums::chatlists::ChatlistInvite::Already(inv) => {
                let _ = self.build_peer_map(inv.users, inv.chats).await;
                Ok(ChatlistInviteInfo::AlreadyJoined {
                    filter_id: inv.filter_id,
                    missing_peer_ids: inv.missing_peers.into_iter().map(Into::into).collect(),
                    already_peer_ids: inv.already_peers.into_iter().map(Into::into).collect(),
                })
            }
        }
    }

    /// Join a shareable folder invite (`chatlists.joinChatlistInvite`).
    pub async fn join_chatlist_invite(
        &self,
        slug: &str,
        peers: Vec<PeerRef>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::chatlists::JoinChatlistInvite {
            slug: slug.to_string(),
            peers: peers.into_iter().map(Into::into).collect(),
        })
        .await
        .map(drop)
    }

    /// Fetch Saved Messages sub-dialogs (`messages.getSavedDialogs`).
    pub async fn saved_dialogs(
        &self,
        exclude_pinned: bool,
        offset_date: i32,
        offset_id: i32,
        offset_peer: Option<PeerRef>,
        limit: i32,
    ) -> Result<Vec<SavedDialogSummary>, InvocationError> {
        let res = self
            .invoke(&tl::functions::messages::GetSavedDialogs {
                exclude_pinned,
                parent_peer: None,
                offset_date,
                offset_id,
                offset_peer: offset_peer.map_or(tl::enums::InputPeer::Empty, Into::into),
                limit: limit.clamp(1, 100),
                hash: 0,
            })
            .await?;

        let (dialogs, users, chats) = match res {
            tl::enums::messages::SavedDialogs::Dialogs(d) => (d.dialogs, d.users, d.chats),
            tl::enums::messages::SavedDialogs::Slice(d) => (d.dialogs, d.users, d.chats),
            tl::enums::messages::SavedDialogs::NotModified(_) => return Ok(Vec::new()),
        };

        let _ = self.build_peer_map(users, chats).await;
        Ok(dialogs.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod tests;
