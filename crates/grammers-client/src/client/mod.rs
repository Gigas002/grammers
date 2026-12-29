// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Contains client-specific configuration and types.

#[cfg(feature = "account-settings")]
mod account_settings;
mod auth;
#[cfg(feature = "auth-extended")]
mod auth_extended;
mod bots;
mod chats;
#[allow(clippy::module_inception)]
mod client;
#[cfg(feature = "contacts")]
mod contacts;
mod dialogs;
mod files;
#[cfg(feature = "folders")]
mod folders;
#[cfg(feature = "inline-bots")]
mod inline_bots;
mod iter_buffer;
mod messages;
mod net;
#[cfg(feature = "reactions")]
mod reactions;
#[cfg(feature = "scheduling")]
mod scheduling;
#[cfg(feature = "stickers")]
mod stickers;
#[cfg(feature = "topics")]
mod topics;
mod updates;

#[cfg(feature = "account-settings")]
pub use account_settings::{
    AuthorizationInfo, CloudPasswordSettings, CloudPasswordState, GlobalPrivacyConfig,
    InputPrivacyRuleSpec, NotifySettings, NotifyTarget, PrivacyKey, PrivacyRule, ReportOption,
    ReportOutcome, WebAuthorizationInfo,
};
pub use auth::{LoginToken, PasswordToken, SignInError};
#[cfg(feature = "auth-extended")]
pub use auth_extended::{
    EmailVerifyPurpose, EmailVerifyResult, NearestDcInfo, QrLoginState, QrLoginToken,
    SentEmailCodeInfo,
};
pub use bots::{InlineResult, InlineResultIter};
pub use chats::{ParticipantIter, ParticipantPermissions, ProfilePhotoIter};
pub(crate) use client::ClientInner;
pub use client::{Client, ClientConfiguration};
#[cfg(feature = "contacts")]
pub use contacts::{ContactEntry, ImportedContactsResult, NewContact};
pub use dialogs::DialogIter;
pub use files::DownloadIter;
#[cfg(feature = "transfers")]
pub use files::{FileReferenceRefresher, TransferCancel, TransferProgress, UploadOptions};
#[cfg(feature = "folders")]
pub use folders::{ChatlistInviteInfo, DialogFolder, ExportedChatlistInfo, SavedDialogSummary};
#[cfg(feature = "inline-bots")]
pub use inline_bots::{InlineResultKind, InlineSendOptions, classify_inline_result};
pub use iter_buffer::IterBuffer;
pub use messages::{GlobalSearchIter, MessageIter, SearchIter};
#[cfg(feature = "reactions")]
pub use reactions::{
    AvailableReactionInfo, ChatAvailableReactions, MessagePeerReactionInfo, MessageReactionsPage,
    ReactionKind, merge_chosen_reactions,
};
#[cfg(feature = "scheduling")]
pub use scheduling::ScheduleTime;
#[cfg(feature = "stickers")]
pub use stickers::{StickerItem, StickerSetContents, StickerSetSelector, StickerSetSummary};
#[cfg(feature = "topics")]
pub use topics::{ForumTopicInfo, ForumTopicsPage};
pub use updates::UpdateStream;
