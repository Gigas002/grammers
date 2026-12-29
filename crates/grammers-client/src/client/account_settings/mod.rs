// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in account settings wrappers: privacy rules, notification settings,
//! message reports, active sessions, web authorizations, and 2FA cloud password info.

#![cfg(feature = "account-settings")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;

mod options;
mod sounds;

pub use options::SensitiveContent;
pub use sounds::NotificationSound;

/// Privacy setting key covering all Layer 238 `InputPrivacyKey` variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyKey {
    StatusTimestamp,
    ChatInvite,
    PhoneCall,
    PhoneP2P,
    Forwards,
    ProfilePhoto,
    PhoneNumber,
    AddedByPhone,
    VoiceMessages,
    About,
    Birthday,
    StarGiftsAutoSave,
    NoPaidMessages,
    SavedMusic,
}

impl From<PrivacyKey> for tl::enums::InputPrivacyKey {
    fn from(key: PrivacyKey) -> Self {
        use tl::enums::InputPrivacyKey as K;
        match key {
            PrivacyKey::StatusTimestamp => K::StatusTimestamp,
            PrivacyKey::ChatInvite => K::ChatInvite,
            PrivacyKey::PhoneCall => K::PhoneCall,
            PrivacyKey::PhoneP2P => K::PhoneP2P,
            PrivacyKey::Forwards => K::Forwards,
            PrivacyKey::ProfilePhoto => K::ProfilePhoto,
            PrivacyKey::PhoneNumber => K::PhoneNumber,
            PrivacyKey::AddedByPhone => K::AddedByPhone,
            PrivacyKey::VoiceMessages => K::VoiceMessages,
            PrivacyKey::About => K::About,
            PrivacyKey::Birthday => K::Birthday,
            PrivacyKey::StarGiftsAutoSave => K::StarGiftsAutoSave,
            PrivacyKey::NoPaidMessages => K::NoPaidMessages,
            PrivacyKey::SavedMusic => K::SavedMusic,
        }
    }
}

/// Decoded Telegram privacy rule returned by `account.getPrivacy` / `account.setPrivacy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrivacyRule {
    AllowContacts,
    AllowAll,
    AllowUsers(Vec<i64>),
    DisallowContacts,
    DisallowAll,
    DisallowUsers(Vec<i64>),
    AllowChatParticipants(Vec<i64>),
    DisallowChatParticipants(Vec<i64>),
    AllowCloseFriends,
    AllowPremium,
    AllowBots,
    DisallowBots,
}

impl From<tl::enums::PrivacyRule> for PrivacyRule {
    fn from(raw: tl::enums::PrivacyRule) -> Self {
        use tl::enums::PrivacyRule as R;
        match raw {
            R::PrivacyValueAllowContacts => Self::AllowContacts,
            R::PrivacyValueAllowAll => Self::AllowAll,
            R::PrivacyValueAllowUsers(u) => Self::AllowUsers(u.users),
            R::PrivacyValueDisallowContacts => Self::DisallowContacts,
            R::PrivacyValueDisallowAll => Self::DisallowAll,
            R::PrivacyValueDisallowUsers(u) => Self::DisallowUsers(u.users),
            R::PrivacyValueAllowChatParticipants(c) => Self::AllowChatParticipants(c.chats),
            R::PrivacyValueDisallowChatParticipants(c) => Self::DisallowChatParticipants(c.chats),
            R::PrivacyValueAllowCloseFriends => Self::AllowCloseFriends,
            R::PrivacyValueAllowPremium => Self::AllowPremium,
            R::PrivacyValueAllowBots => Self::AllowBots,
            R::PrivacyValueDisallowBots => Self::DisallowBots,
        }
    }
}

/// Input privacy rule specification passed to [`Client::set_privacy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputPrivacyRuleSpec {
    AllowContacts,
    AllowAll,
    AllowUsers(Vec<PeerRef>),
    DisallowContacts,
    DisallowAll,
    DisallowUsers(Vec<PeerRef>),
    AllowChatParticipants(Vec<i64>),
    DisallowChatParticipants(Vec<i64>),
    AllowCloseFriends,
    AllowPremium,
    AllowBots,
    DisallowBots,
}

impl From<InputPrivacyRuleSpec> for tl::enums::InputPrivacyRule {
    fn from(rule: InputPrivacyRuleSpec) -> Self {
        use tl::enums::InputPrivacyRule as R;
        match rule {
            InputPrivacyRuleSpec::AllowContacts => R::InputPrivacyValueAllowContacts,
            InputPrivacyRuleSpec::AllowAll => R::InputPrivacyValueAllowAll,
            InputPrivacyRuleSpec::AllowUsers(users) => tl::types::InputPrivacyValueAllowUsers {
                users: users.into_iter().map(Into::into).collect(),
            }
            .into(),
            InputPrivacyRuleSpec::DisallowContacts => R::InputPrivacyValueDisallowContacts,
            InputPrivacyRuleSpec::DisallowAll => R::InputPrivacyValueDisallowAll,
            InputPrivacyRuleSpec::DisallowUsers(users) => {
                tl::types::InputPrivacyValueDisallowUsers {
                    users: users.into_iter().map(Into::into).collect(),
                }
                .into()
            }
            InputPrivacyRuleSpec::AllowChatParticipants(chats) => {
                tl::types::InputPrivacyValueAllowChatParticipants { chats }.into()
            }
            InputPrivacyRuleSpec::DisallowChatParticipants(chats) => {
                tl::types::InputPrivacyValueDisallowChatParticipants { chats }.into()
            }
            InputPrivacyRuleSpec::AllowCloseFriends => R::InputPrivacyValueAllowCloseFriends,
            InputPrivacyRuleSpec::AllowPremium => R::InputPrivacyValueAllowPremium,
            InputPrivacyRuleSpec::AllowBots => R::InputPrivacyValueAllowBots,
            InputPrivacyRuleSpec::DisallowBots => R::InputPrivacyValueDisallowBots,
        }
    }
}

/// Account-wide global privacy settings (`GlobalPrivacySettings`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalPrivacyConfig {
    pub archive_and_mute_new_noncontact_peers: bool,
    pub keep_archived_unmuted: bool,
    pub keep_archived_folders: bool,
    pub hide_read_marks: bool,
    pub new_noncontact_peers_require_premium: bool,
    pub display_gifts_button: bool,
    pub noncontact_peers_paid_stars: Option<i64>,
    /// The kinds of gifts that nobody can send to the account.
    pub disallowed_gifts: Option<tl::enums::DisallowedGiftsSettings>,
}

impl From<tl::enums::GlobalPrivacySettings> for GlobalPrivacyConfig {
    fn from(raw: tl::enums::GlobalPrivacySettings) -> Self {
        match raw {
            tl::enums::GlobalPrivacySettings::Settings(s) => Self {
                archive_and_mute_new_noncontact_peers: s.archive_and_mute_new_noncontact_peers,
                keep_archived_unmuted: s.keep_archived_unmuted,
                keep_archived_folders: s.keep_archived_folders,
                hide_read_marks: s.hide_read_marks,
                new_noncontact_peers_require_premium: s.new_noncontact_peers_require_premium,
                display_gifts_button: s.display_gifts_button,
                noncontact_peers_paid_stars: s.noncontact_peers_paid_stars,
                disallowed_gifts: s.disallowed_gifts,
            },
        }
    }
}

impl From<GlobalPrivacyConfig> for tl::enums::GlobalPrivacySettings {
    fn from(cfg: GlobalPrivacyConfig) -> Self {
        tl::types::GlobalPrivacySettings {
            archive_and_mute_new_noncontact_peers: cfg.archive_and_mute_new_noncontact_peers,
            keep_archived_unmuted: cfg.keep_archived_unmuted,
            keep_archived_folders: cfg.keep_archived_folders,
            hide_read_marks: cfg.hide_read_marks,
            new_noncontact_peers_require_premium: cfg.new_noncontact_peers_require_premium,
            display_gifts_button: cfg.display_gifts_button,
            noncontact_peers_paid_stars: cfg.noncontact_peers_paid_stars,
            disallowed_gifts: cfg.disallowed_gifts,
        }
        .into()
    }
}

/// Target scope or peer for notification settings (`InputNotifyPeer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyTarget {
    Peer(PeerRef),
    Users,
    Chats,
    Broadcasts,
    ForumTopic { peer: PeerRef, top_msg_id: i32 },
    Community(PeerRef),
}

impl From<NotifyTarget> for tl::enums::InputNotifyPeer {
    fn from(target: NotifyTarget) -> Self {
        match target {
            NotifyTarget::Peer(peer) => tl::types::InputNotifyPeer { peer: peer.into() }.into(),
            NotifyTarget::Users => tl::enums::InputNotifyPeer::InputNotifyUsers,
            NotifyTarget::Chats => tl::enums::InputNotifyPeer::InputNotifyChats,
            NotifyTarget::Broadcasts => tl::enums::InputNotifyPeer::InputNotifyBroadcasts,
            NotifyTarget::ForumTopic { peer, top_msg_id } => tl::types::InputNotifyForumTopic {
                peer: peer.into(),
                top_msg_id,
            }
            .into(),
            NotifyTarget::Community(community) => tl::types::InputNotifyCommunity {
                community: community.into(),
            }
            .into(),
        }
    }
}

/// Notification settings for a peer, forum topic, or global scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifySettings {
    pub show_previews: Option<bool>,
    pub silent: Option<bool>,
    pub mute_until: Option<i32>,
    pub stories_muted: Option<bool>,
    pub stories_hide_sender: Option<bool>,
    /// The sound for messages, on the platform where this is running.
    pub sound: Option<NotificationSound>,
    /// The sound for stories, on the platform where this is running.
    pub stories_sound: Option<NotificationSound>,
}

impl From<tl::enums::PeerNotifySettings> for NotifySettings {
    fn from(raw: tl::enums::PeerNotifySettings) -> Self {
        let tl::enums::PeerNotifySettings::Settings(mut s) = raw;
        let [sound, stories_sound] = sounds::platform_sounds(&mut s);
        Self {
            show_previews: s.show_previews,
            silent: s.silent,
            mute_until: s.mute_until,
            stories_muted: s.stories_muted,
            stories_hide_sender: s.stories_hide_sender,
            sound,
            stories_sound,
        }
    }
}

impl From<NotifySettings> for tl::enums::InputPeerNotifySettings {
    fn from(s: NotifySettings) -> Self {
        tl::types::InputPeerNotifySettings {
            show_previews: s.show_previews,
            silent: s.silent,
            mute_until: s.mute_until,
            sound: s.sound.map(Into::into),
            stories_muted: s.stories_muted,
            stories_hide_sender: s.stories_hide_sender,
            stories_sound: s.stories_sound.map(Into::into),
        }
        .into()
    }
}

/// One choice in a multi-step Telegram moderation report (`MessageReportOption`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOption {
    pub text: String,
    pub option: Vec<u8>,
}

/// Outcome of calling [`Client::report_messages`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportOutcome {
    ChooseOption {
        title: String,
        options: Vec<ReportOption>,
    },
    AddComment {
        optional: bool,
        option: Vec<u8>,
    },
    Reported,
}

impl From<tl::enums::ReportResult> for ReportOutcome {
    fn from(raw: tl::enums::ReportResult) -> Self {
        match raw {
            tl::enums::ReportResult::ChooseOption(r) => Self::ChooseOption {
                title: r.title,
                options: r
                    .options
                    .into_iter()
                    .map(|opt| {
                        let tl::enums::MessageReportOption::Option(o) = opt;
                        ReportOption {
                            text: o.text,
                            option: o.option,
                        }
                    })
                    .collect(),
            },
            tl::enums::ReportResult::AddComment(r) => Self::AddComment {
                optional: r.optional,
                option: r.option,
            },
            tl::enums::ReportResult::Reported => Self::Reported,
        }
    }
}

/// An active Telegram client session (`Authorization`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizationInfo {
    pub current: bool,
    pub official_app: bool,
    pub password_pending: bool,
    pub encrypted_requests_disabled: bool,
    pub call_requests_disabled: bool,
    pub unconfirmed: bool,
    pub hash: i64,
    pub device_model: String,
    pub platform: String,
    pub system_version: String,
    pub api_id: i32,
    pub app_name: String,
    pub app_version: String,
    pub date_created: i32,
    pub date_active: i32,
    pub ip: String,
    pub country: String,
    pub region: String,
}

impl From<tl::enums::Authorization> for AuthorizationInfo {
    fn from(raw: tl::enums::Authorization) -> Self {
        let tl::enums::Authorization::Authorization(a) = raw;
        Self {
            current: a.current,
            official_app: a.official_app,
            password_pending: a.password_pending,
            encrypted_requests_disabled: a.encrypted_requests_disabled,
            call_requests_disabled: a.call_requests_disabled,
            unconfirmed: a.unconfirmed,
            hash: a.hash,
            device_model: a.device_model,
            platform: a.platform,
            system_version: a.system_version,
            api_id: a.api_id,
            app_name: a.app_name,
            app_version: a.app_version,
            date_created: a.date_created,
            date_active: a.date_active,
            ip: a.ip,
            country: a.country,
            region: a.region,
        }
    }
}

/// A connected Telegram Login website (`WebAuthorization`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAuthorizationInfo {
    pub hash: i64,
    pub bot_id: i64,
    pub domain: String,
    pub browser: String,
    pub platform: String,
    pub date_created: i32,
    pub date_active: i32,
    pub ip: String,
    pub region: String,
}

impl From<tl::enums::WebAuthorization> for WebAuthorizationInfo {
    fn from(raw: tl::enums::WebAuthorization) -> Self {
        let tl::enums::WebAuthorization::Authorization(w) = raw;
        Self {
            hash: w.hash,
            bot_id: w.bot_id,
            domain: w.domain,
            browser: w.browser,
            platform: w.platform,
            date_created: w.date_created,
            date_active: w.date_active,
            ip: w.ip,
            region: w.region,
        }
    }
}

/// Summary of the account's 2FA cloud password state (`account.Password`).
#[derive(Clone, Debug)]
pub struct CloudPasswordState {
    pub has_password: bool,
    pub has_recovery: bool,
    pub has_secure_values: bool,
    pub hint: Option<String>,
    pub email_unconfirmed_pattern: Option<String>,
    pub login_email_pattern: Option<String>,
    pub pending_reset_date: Option<i32>,
    pub raw: Box<tl::types::account::Password>,
}

impl From<tl::enums::account::Password> for CloudPasswordState {
    fn from(raw: tl::enums::account::Password) -> Self {
        let tl::enums::account::Password::Password(p) = raw;
        Self {
            has_password: p.has_password,
            has_recovery: p.has_recovery,
            has_secure_values: p.has_secure_values,
            hint: p.hint.clone(),
            email_unconfirmed_pattern: p.email_unconfirmed_pattern.clone(),
            login_email_pattern: p.login_email_pattern.clone(),
            pending_reset_date: p.pending_reset_date,
            raw: Box::new(p),
        }
    }
}

/// Decrypted 2FA recovery settings (`account.PasswordSettings`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudPasswordSettings {
    pub email: Option<String>,
}

impl From<tl::enums::account::PasswordSettings> for CloudPasswordSettings {
    fn from(raw: tl::enums::account::PasswordSettings) -> Self {
        let tl::enums::account::PasswordSettings::Settings(s) = raw;
        Self { email: s.email }
    }
}

impl Client {
    /// Get privacy rules for `key` (`account.getPrivacy`).
    pub async fn get_privacy(&self, key: PrivacyKey) -> Result<Vec<PrivacyRule>, InvocationError> {
        let tl::enums::account::PrivacyRules::Rules(res) = self
            .invoke(&tl::functions::account::GetPrivacy { key: key.into() })
            .await?;
        let _ = self.build_peer_map(res.users, res.chats).await;
        Ok(res.rules.into_iter().map(Into::into).collect())
    }

    /// Update privacy rules for `key` (`account.setPrivacy`).
    pub async fn set_privacy(
        &self,
        key: PrivacyKey,
        rules: Vec<InputPrivacyRuleSpec>,
    ) -> Result<Vec<PrivacyRule>, InvocationError> {
        let tl::enums::account::PrivacyRules::Rules(res) = self
            .invoke(&tl::functions::account::SetPrivacy {
                key: key.into(),
                rules: rules.into_iter().map(Into::into).collect(),
            })
            .await?;
        let _ = self.build_peer_map(res.users, res.chats).await;
        Ok(res.rules.into_iter().map(Into::into).collect())
    }

    /// Get account-wide global privacy settings (`account.getGlobalPrivacySettings`).
    pub async fn global_privacy_settings(&self) -> Result<GlobalPrivacyConfig, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::GetGlobalPrivacySettings {})
            .await?;
        Ok(raw.into())
    }

    /// Update account-wide global privacy settings (`account.setGlobalPrivacySettings`).
    pub async fn set_global_privacy_settings(
        &self,
        settings: GlobalPrivacyConfig,
    ) -> Result<GlobalPrivacyConfig, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::SetGlobalPrivacySettings {
                settings: settings.into(),
            })
            .await?;
        Ok(raw.into())
    }

    /// Get notification settings for a peer, forum topic, or scope (`account.getNotifySettings`).
    pub async fn get_notify_settings(
        &self,
        target: NotifyTarget,
    ) -> Result<NotifySettings, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::GetNotifySettings {
                peer: target.into(),
            })
            .await?;
        Ok(raw.into())
    }

    /// Update notification settings for a peer, forum topic, or scope (`account.updateNotifySettings`).
    pub async fn update_notify_settings(
        &self,
        target: NotifyTarget,
        settings: NotifySettings,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::UpdateNotifySettings {
            peer: target.into(),
            settings: settings.into(),
        })
        .await
    }

    /// Submit a step in the Telegram moderation report flow (`messages.report`).
    pub async fn report_messages<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_ids: &[i32],
        option: &[u8],
        message: &str,
    ) -> Result<ReportOutcome, InvocationError> {
        let raw = self
            .invoke(&tl::functions::messages::Report {
                peer: peer.into().into(),
                id: message_ids.to_vec(),
                option: option.to_vec(),
                message: message.to_string(),
            })
            .await?;
        Ok(raw.into())
    }

    /// List all active sessions and the authorization TTL in days (`account.getAuthorizations`).
    pub async fn active_sessions(&self) -> Result<(i32, Vec<AuthorizationInfo>), InvocationError> {
        let tl::enums::account::Authorizations::Authorizations(auths) = self
            .invoke(&tl::functions::account::GetAuthorizations {})
            .await?;
        Ok((
            auths.authorization_ttl_days,
            auths.authorizations.into_iter().map(Into::into).collect(),
        ))
    }

    /// Terminate one session by its `hash` (`account.resetAuthorization`).
    pub async fn reset_session(&self, hash: i64) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::ResetAuthorization { hash })
            .await
    }

    /// Terminate all sessions other than the current one (`auth.resetAuthorizations`).
    pub async fn reset_other_sessions(&self) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::auth::ResetAuthorizations {})
            .await
    }

    /// Change security settings for an active session (`account.changeAuthorizationSettings`).
    pub async fn change_session_settings(
        &self,
        hash: i64,
        confirmed: bool,
        encrypted_requests_disabled: Option<bool>,
        call_requests_disabled: Option<bool>,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::ChangeAuthorizationSettings {
            confirmed,
            hash,
            encrypted_requests_disabled,
            call_requests_disabled,
        })
        .await
    }

    /// Set the idle authorization termination TTL in days (`account.setAuthorizationTTL`).
    pub async fn set_session_ttl(&self, ttl_days: i32) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::SetAuthorizationTtl {
            authorization_ttl_days: ttl_days,
        })
        .await
    }

    /// List connected Telegram Login websites (`account.getWebAuthorizations`).
    pub async fn web_authorizations(&self) -> Result<Vec<WebAuthorizationInfo>, InvocationError> {
        let tl::enums::account::WebAuthorizations::Authorizations(res) = self
            .invoke(&tl::functions::account::GetWebAuthorizations {})
            .await?;
        let _ = self.build_peer_map(res.users, Vec::new()).await;
        Ok(res.authorizations.into_iter().map(Into::into).collect())
    }

    /// Disconnect a single connected website (`account.resetWebAuthorization`).
    pub async fn reset_web_authorization(&self, hash: i64) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::ResetWebAuthorization { hash })
            .await
    }

    /// Disconnect all connected websites (`account.resetWebAuthorizations`).
    pub async fn reset_all_web_authorizations(&self) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::ResetWebAuthorizations {})
            .await
    }

    /// Query the account's 2FA cloud password state (`account.getPassword`).
    pub async fn cloud_password_state(&self) -> Result<CloudPasswordState, InvocationError> {
        let raw = self.invoke(&tl::functions::account::GetPassword {}).await?;
        Ok(raw.into())
    }

    /// Retrieve current 2FA cloud password settings (`account.getPasswordSettings`).
    pub async fn cloud_password_settings(
        &self,
        srp_check: tl::enums::InputCheckPasswordSrp,
    ) -> Result<CloudPasswordSettings, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::GetPasswordSettings {
                password: srp_check,
            })
            .await?;
        Ok(raw.into())
    }

    /// Update 2FA cloud password settings (`account.updatePasswordSettings`).
    pub async fn update_cloud_password_settings(
        &self,
        srp_check: tl::enums::InputCheckPasswordSrp,
        new_settings: tl::enums::account::PasswordInputSettings,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::UpdatePasswordSettings {
            password: srp_check,
            new_settings,
        })
        .await
    }
}

#[cfg(test)]
mod tests;
