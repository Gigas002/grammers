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
mod affected;
mod auth;
#[cfg(feature = "auth-extended")]
mod auth_extended;
mod bots;
#[cfg(feature = "bots-extended")]
mod bots_extended;
#[cfg(feature = "calls")]
mod calls;
mod chats;
#[allow(clippy::module_inception)]
mod client;
#[cfg(feature = "contacts")]
mod contacts;
mod dialogs;
#[cfg(feature = "drafts")]
mod drafts;
#[cfg(feature = "file-cache")]
mod file_cache;
mod files;
#[cfg(feature = "folders")]
mod folders;
mod history;
#[cfg(feature = "inline-bots")]
mod inline_bots;
mod iter_buffer;
#[cfg(feature = "message-links")]
mod message_links;
mod messages;
mod net;
#[cfg(feature = "passkeys")]
mod passkeys;
#[cfg(feature = "peer-admin")]
mod peer_admin;
#[cfg(feature = "polls")]
mod polls;
#[cfg(feature = "profile")]
mod profile;
#[cfg(feature = "reactions")]
mod reactions;
#[cfg(feature = "scheduling")]
mod scheduling;
#[cfg(feature = "sponsored")]
mod sponsored;
#[cfg(feature = "stickers")]
mod stickers;
#[cfg(feature = "stories")]
mod stories;
#[cfg(feature = "topics")]
mod topics;
#[cfg(feature = "transcribe")]
mod transcribe;
#[cfg(feature = "translate")]
mod translate;
mod updates;

#[cfg(test)]
mod tests;

/// Why a request failed if Telegram answers that nothing changed since the last one.
const NOT_MODIFIED_REASON: &str = "the response is not modified, but no hash was sent";

#[cfg(feature = "account-settings")]
pub use account_settings::{
    AuthorizationInfo, CloudPasswordSettings, CloudPasswordState, GlobalPrivacyConfig,
    InputPrivacyRuleSpec, NotificationSound, NotifySettings, NotifyTarget, PrivacyKey, PrivacyRule,
    ReportOption, ReportOutcome, SensitiveContent, WebAuthorizationInfo,
};
pub use auth::{LoginToken, PasswordToken, SignInError};
#[cfg(feature = "auth-extended")]
pub use auth_extended::{
    EmailVerifyPurpose, EmailVerifyResult, NearestDcInfo, QrLoginState, QrLoginToken,
    SentEmailCodeInfo,
};
pub use bots::{InlineResult, InlineResultIter};
#[cfg(feature = "bots-extended")]
pub use bots_extended::{BotCallbackAnswerInfo, BotCommandInfo, extract_bot_commands};
#[cfg(feature = "calls")]
pub use calls::{
    ActiveGroupCall, ActivePhoneCall, CallDiscardReason, CallProtocol, GroupCallDetails,
    GroupCallInfo, GroupCallJoinOptions, GroupCallParticipantEdit, GroupCallParticipantInfo,
    GroupCallParticipantsPage, GroupCallRef, GroupCallStreamRtmpUrl, PhoneCallRef, PhoneCallState,
};
pub use chats::{ParticipantIter, ParticipantPermissions, ProfilePhotoIter};
pub(crate) use client::ClientInner;
pub use client::{Client, ClientConfiguration};
#[cfg(feature = "contacts")]
pub use contacts::{
    BlockFromReplies, BlockList, BlockedIter, BlockedPeer, ContactEntry, ImportedContactsResult,
    NewContact,
};
pub use dialogs::DialogIter;
#[cfg(feature = "drafts")]
pub use drafts::ChatDraft;
#[cfg(feature = "file-cache")]
pub use file_cache::{CacheLimits, CacheStatistics, CacheUsage, CachedFile, FileCache};
pub use files::DownloadIter;
#[cfg(feature = "transfers")]
pub use files::{FileReferenceRefresher, TransferCancel, TransferProgress, UploadOptions};
#[cfg(feature = "folders")]
pub use folders::{
    ChatList, ChatlistInviteInfo, DialogFolder, ExportedChatlistInfo, SavedDialogSummary,
};
pub use history::MessageViews;
#[cfg(feature = "inline-bots")]
pub use inline_bots::{InlineResultKind, InlineSendOptions, classify_inline_result};
pub use iter_buffer::IterBuffer;
#[cfg(feature = "message-links")]
pub use message_links::LinkOptions;
pub use messages::{GlobalSearchIter, HistoryIter, MessageIter, SearchIter};
#[cfg(feature = "passkeys")]
pub use passkeys::{
    PasskeyInfo, PasskeyLoginCredential, PasskeyLoginMigration, PasskeyRegistrationCredential,
};
#[cfg(feature = "peer-admin")]
pub use peer_admin::{AdminLogEventInfo, ChatInviteImporterInfo, ExportedInviteInfo};
#[cfg(feature = "polls")]
pub use polls::{NewPoll, NewTodoList, PollVoteEntry, PollVotesPage};
#[cfg(feature = "reactions")]
pub use reactions::{
    AvailableReactionInfo, ChatAvailableReactions, MessagePeerReactionInfo, MessageReactionsPage,
    ReactionChoice, ReactionChoices, ReactionKind, ReactionLists, ReactionsUnavailable,
    merge_chosen_reactions,
};
#[cfg(feature = "scheduling")]
pub use scheduling::ScheduleTime;
#[cfg(feature = "sponsored")]
pub use sponsored::{
    SponsoredClick, SponsoredMessage, SponsoredMessages, SponsoredReport, SponsoredReportOption,
};
#[cfg(feature = "stickers")]
pub use stickers::{StickerItem, StickerSetContents, StickerSetSelector, StickerSetSummary};
#[cfg(feature = "stories")]
pub use stories::{
    AllStoriesResponse, NewStory, PeerStoriesFeed, StoriesPage, StoriesStealthModeInfo,
    StoryAlbumInfo, StoryAlbumsResponse, StoryDetails, StoryEdit, StoryEntry, StoryViewerInfo,
    StoryViewsPage, StoryViewsSummary,
};
#[cfg(feature = "topics")]
pub use topics::{ForumTopicInfo, ForumTopicsPage, ThreadIter};
#[cfg(feature = "transcribe")]
pub use transcribe::TranscribedAudio;
#[cfg(feature = "translate")]
pub use translate::{TranslateOptions, TranslatedText};
pub use updates::UpdateStream;
