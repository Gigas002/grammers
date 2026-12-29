// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in group/channel creation, administration, invite links, join requests, and admin log.

#![cfg(feature = "peer-admin")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use super::Client;

/// Metadata for an exported chat invite link (`ChatInviteExported`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedInviteInfo {
    pub link: String,
    pub title: Option<String>,
    pub admin_id: i64,
    pub date: i32,
    pub expire_date: Option<i32>,
    pub usage_limit: Option<i32>,
    pub usage: Option<i32>,
    pub requested: Option<i32>,
    pub revoked: bool,
    pub permanent: bool,
    pub request_needed: bool,
}

impl ExportedInviteInfo {
    /// Convert a raw [`tl::enums::ExportedChatInvite`], returning `None` for non-link variants.
    pub fn from_raw(raw: tl::enums::ExportedChatInvite) -> Option<Self> {
        match raw {
            tl::enums::ExportedChatInvite::ChatInviteExported(inv) => Some(Self {
                link: inv.link,
                title: inv.title,
                admin_id: inv.admin_id,
                date: inv.date,
                expire_date: inv.expire_date,
                usage_limit: inv.usage_limit,
                usage: inv.usage,
                requested: inv.requested,
                revoked: inv.revoked,
                permanent: inv.permanent,
                request_needed: inv.request_needed,
            }),
            tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests => None,
        }
    }
}

/// One user who joined or requested to join via an invite link (`ChatInviteImporter`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatInviteImporterInfo {
    pub user_id: i64,
    pub date: i32,
    pub about: Option<String>,
    pub approved_by: Option<i64>,
    pub requested: bool,
    pub via_chatlist: bool,
}

impl From<tl::enums::ChatInviteImporter> for ChatInviteImporterInfo {
    fn from(raw: tl::enums::ChatInviteImporter) -> Self {
        let tl::enums::ChatInviteImporter::Importer(imp) = raw;
        Self {
            user_id: imp.user_id,
            date: imp.date,
            about: imp.about,
            approved_by: imp.approved_by,
            requested: imp.requested,
            via_chatlist: imp.via_chatlist,
        }
    }
}

/// One entry in a channel's admin log (`ChannelAdminLogEvent`).
#[derive(Clone, Debug)]
pub struct AdminLogEventInfo {
    pub id: i64,
    pub date: i32,
    pub user_id: i64,
    pub action: tl::enums::ChannelAdminLogEventAction,
}

impl From<tl::enums::ChannelAdminLogEvent> for AdminLogEventInfo {
    fn from(raw: tl::enums::ChannelAdminLogEvent) -> Self {
        let tl::enums::ChannelAdminLogEvent::Event(ev) = raw;
        Self {
            id: ev.id,
            date: ev.date,
            user_id: ev.user_id,
            action: ev.action,
        }
    }
}

impl Client {
    /// Create a new basic group (`messages.createChat`).
    pub async fn create_group(
        &self,
        title: &str,
        users: Vec<PeerRef>,
        ttl_period: Option<i32>,
    ) -> Result<tl::enums::messages::InvitedUsers, InvocationError> {
        self.invoke(&tl::functions::messages::CreateChat {
            users: users.into_iter().map(Into::into).collect(),
            title: title.to_string(),
            ttl_period,
        })
        .await
    }

    /// Create a new broadcast channel, supergroup, or forum (`channels.createChannel`).
    pub async fn create_channel(
        &self,
        title: &str,
        about: &str,
        broadcast: bool,
        megagroup: bool,
        forum: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::channels::CreateChannel {
            broadcast,
            megagroup,
            for_import: false,
            forum,
            title: title.to_string(),
            about: about.to_string(),
            geo_point: None,
            address: None,
            ttl_period: None,
        })
        .await
    }

    /// Migrate a basic group to a supergroup (`messages.migrateChat`).
    pub async fn migrate_group_to_supergroup(
        &self,
        chat_id: i64,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::messages::MigrateChat { chat_id })
            .await
    }

    /// Edit the title of a basic group or channel/supergroup.
    pub async fn edit_title<C: Into<PeerRef>>(
        &self,
        chat: C,
        title: &str,
    ) -> Result<(), InvocationError> {
        let chat = chat.into();
        match chat.id.kind() {
            PeerKind::Channel => self
                .invoke(&tl::functions::channels::EditTitle {
                    channel: chat.into(),
                    title: title.to_string(),
                })
                .await
                .map(drop),
            PeerKind::Chat => self
                .invoke(&tl::functions::messages::EditChatTitle {
                    chat_id: chat.into(),
                    title: title.to_string(),
                })
                .await
                .map(drop),
            PeerKind::User => Ok(()),
        }
    }

    /// Edit the description (`about`) of a group or channel (`messages.editChatAbout`).
    pub async fn edit_about<C: Into<PeerRef>>(
        &self,
        chat: C,
        about: &str,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::messages::EditChatAbout {
            peer: chat.into().into(),
            about: about.to_string(),
        })
        .await
    }

    /// Update the public username of a supergroup or channel (`channels.updateUsername`).
    pub async fn edit_username<C: Into<PeerRef>>(
        &self,
        channel: C,
        username: &str,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::channels::UpdateUsername {
            channel: channel.into().into(),
            username: username.to_string(),
        })
        .await
    }

    /// Configure slow-mode delay in seconds (`channels.toggleSlowMode`).
    pub async fn set_slowmode_delay<C: Into<PeerRef>>(
        &self,
        channel: C,
        seconds: i32,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::channels::ToggleSlowMode {
            channel: channel.into().into(),
            seconds,
        })
        .await
        .map(drop)
    }

    /// Update default member permissions (`messages.editChatDefaultBannedRights`).
    pub async fn set_default_banned_rights<C: Into<PeerRef>>(
        &self,
        chat: C,
        banned_rights: tl::types::ChatBannedRights,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::EditChatDefaultBannedRights {
            peer: chat.into().into(),
            banned_rights: banned_rights.into(),
        })
        .await
        .map(drop)
    }

    /// Set which reactions are allowed in a chat (`messages.setChatAvailableReactions`).
    pub async fn set_chat_available_reactions<C: Into<PeerRef>>(
        &self,
        chat: C,
        available_reactions: tl::enums::ChatReactions,
        reactions_limit: Option<i32>,
        paid_enabled: Option<bool>,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::SetChatAvailableReactions {
            peer: chat.into().into(),
            available_reactions,
            reactions_limit,
            paid_enabled,
        })
        .await
        .map(drop)
    }

    /// Link or unlink a discussion group to a broadcast channel (`channels.setDiscussionGroup`).
    pub async fn set_discussion_group<B: Into<PeerRef>>(
        &self,
        broadcast: B,
        group: Option<PeerRef>,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::channels::SetDiscussionGroup {
            broadcast: broadcast.into().into(),
            group: group.map_or(tl::enums::InputChannel::Empty, Into::into),
        })
        .await
    }

    /// List exported invite links for a chat (`messages.getExportedChatInvites`).
    pub async fn exported_chat_invites<C: Into<PeerRef>, A: Into<PeerRef>>(
        &self,
        chat: C,
        admin: A,
        revoked: bool,
        limit: i32,
    ) -> Result<Vec<ExportedInviteInfo>, InvocationError> {
        let tl::enums::messages::ExportedChatInvites::Invites(res) = self
            .invoke(&tl::functions::messages::GetExportedChatInvites {
                revoked,
                peer: chat.into().into(),
                admin_id: admin.into().into(),
                offset_date: None,
                offset_link: None,
                limit: limit.clamp(1, 100),
            })
            .await?;

        let _ = self.build_peer_map(res.users, Vec::new()).await;
        Ok(res
            .invites
            .into_iter()
            .filter_map(ExportedInviteInfo::from_raw)
            .collect())
    }

    /// Create a new invite link (`messages.exportChatInvite`).
    pub async fn export_chat_invite<C: Into<PeerRef>>(
        &self,
        chat: C,
        title: Option<String>,
        expire_date: Option<i32>,
        usage_limit: Option<i32>,
        request_needed: bool,
    ) -> Result<Option<ExportedInviteInfo>, InvocationError> {
        let raw = self
            .invoke(&tl::functions::messages::ExportChatInvite {
                legacy_revoke_permanent: false,
                request_needed,
                peer: chat.into().into(),
                expire_date,
                usage_limit,
                title,
                subscription_pricing: None,
            })
            .await?;
        Ok(ExportedInviteInfo::from_raw(raw))
    }

    /// Edit or revoke an existing invite link (`messages.editExportedChatInvite`).
    #[allow(clippy::too_many_arguments)]
    pub async fn edit_chat_invite<C: Into<PeerRef>>(
        &self,
        chat: C,
        link: &str,
        revoked: bool,
        title: Option<String>,
        expire_date: Option<i32>,
        usage_limit: Option<i32>,
        request_needed: Option<bool>,
    ) -> Result<Option<ExportedInviteInfo>, InvocationError> {
        let res = self
            .invoke(&tl::functions::messages::EditExportedChatInvite {
                revoked,
                peer: chat.into().into(),
                link: link.to_string(),
                expire_date,
                usage_limit,
                request_needed,
                title,
            })
            .await?;

        let invite = match res {
            tl::enums::messages::ExportedChatInvite::Invite(i) => {
                let _ = self.build_peer_map(i.users, Vec::new()).await;
                i.invite
            }
            tl::enums::messages::ExportedChatInvite::Replaced(i) => {
                let _ = self.build_peer_map(i.users, Vec::new()).await;
                i.new_invite
            }
        };
        Ok(ExportedInviteInfo::from_raw(invite))
    }

    /// List users who joined or requested to join via an invite link (`messages.getChatInviteImporters`).
    pub async fn chat_invite_importers<C: Into<PeerRef>>(
        &self,
        chat: C,
        link: Option<String>,
        requested_only: bool,
        limit: i32,
    ) -> Result<Vec<ChatInviteImporterInfo>, InvocationError> {
        let tl::enums::messages::ChatInviteImporters::Importers(res) = self
            .invoke(&tl::functions::messages::GetChatInviteImporters {
                requested: requested_only,
                subscription_expired: false,
                peer: chat.into().into(),
                link,
                q: None,
                offset_date: 0,
                offset_user: tl::enums::InputUser::Empty,
                limit: limit.clamp(1, 100),
            })
            .await?;
        let _ = self.build_peer_map(res.users, Vec::new()).await;
        Ok(res.importers.into_iter().map(Into::into).collect())
    }

    /// Approve or reject a pending chat join request (`messages.hideChatJoinRequest`).
    pub async fn hide_chat_join_request<C: Into<PeerRef>, U: Into<PeerRef>>(
        &self,
        chat: C,
        user: U,
        approved: bool,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::HideChatJoinRequest {
            approved,
            peer: chat.into().into(),
            user_id: user.into().into(),
        })
        .await
        .map(drop)
    }

    /// Fetch channel admin log events (`channels.getAdminLog`).
    pub async fn admin_log<C: Into<PeerRef>>(
        &self,
        channel: C,
        query: &str,
        max_id: i64,
        min_id: i64,
        limit: i32,
    ) -> Result<Vec<AdminLogEventInfo>, InvocationError> {
        let tl::enums::channels::AdminLogResults::Results(res) = self
            .invoke(&tl::functions::channels::GetAdminLog {
                channel: channel.into().into(),
                q: query.to_string(),
                events_filter: None,
                admins: None,
                max_id,
                min_id,
                limit: limit.clamp(1, 100),
            })
            .await?;
        let _ = self.build_peer_map(res.users, res.chats).await;
        Ok(res.events.into_iter().map(Into::into).collect())
    }
}

#[cfg(test)]
mod tests;
