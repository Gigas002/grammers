# TDLib parity

What TDLib can do and grammers can't, function by function. The goal is to do all that TDLib
does, or better. [PLAN.md](PLAN.md) has the order in which the rest is planned, and its
milestones are the numbers after the arrows here.

Compared with TDLib 1.8.73 (`61f2c63ee`), whose `td_api.tl` has 1,147 functions. Both use layer
238 of Telegram's API, and all the requests that TDLib makes exist in `grammers-tl-types`. So
everything that only needs the server can already be done with `Client::invoke` and raw types.
What's missing are typed methods, and what TDLib does by itself: keeping messages, secret chats
and encrypted calls.

- **Covered**: a typed method or a local feature has the same effect, whatever its name.
- **Partly**: it exists, but can't do something that TDLib can.
- **Missing**: there's only the raw request, or nothing.
- **Not applicable**: it's only there because of how TDLib is made.

The functions were traced through the source of TDLib to the requests that they make, those were
compared with the ones that `grammers-client` makes, and then each function was classified by hand.
Being covered means that the method exists and makes the right request. It was read, and not tried
with Telegram's servers.

| Area | Covered | Partly | Missing | Not applicable | All |
| ---- | ------: | -----: | ------: | -------------: | --: |
| Logging in and sessions | 32 | | 11 | 2 | 45 |
| Password and email | 8 | 2 | 11 | | 21 |
| Account and profile | 16 | | 37 | | 53 |
| Contacts and users | 17 | | 15 | | 32 |
| Lists of chats, folders and search | 15 | | 30 | | 45 |
| Sending and editing messages | 21 | 1 | 10 | | 32 |
| Reading messages | 28 | | 38 | | 66 |
| Text | 4 | | 1 | 10 | 15 |
| Reactions, polls and checklists | 11 | | 14 | | 25 |
| Topics | 10 | | 25 | | 35 |
| Groups and channels | 31 | | 59 | | 90 |
| Notifications | 7 | | 8 | | 15 |
| Files | 10 | | 17 | 5 | 32 |
| Stickers, emoji and backgrounds | 6 | | 64 | | 70 |
| Bots | 4 | 1 | 88 | | 93 |
| Business | | | 53 | | 53 |
| Secret chats | | | 4 | | 4 |
| Calls | 30 | 2 | 29 | | 61 |
| Stories | 17 | 1 | 20 | 1 | 39 |
| Communities, newsfeed and newer parts of the API | 6 | | 67 | | 73 |
| Gifts, Stars, Premium, advertisements and statistics | 12 | | 118 | | 130 |
| TON wallet and Passport | | | 52 | | 52 |
| Network and proxies | 7 | | 2 | | 9 |
| Support for applications | 1 | 2 | 32 | | 35 |
| TDLib itself | | | | 22 | 22 |
| **All** | **293** | **9** | **805** | **40** | **1147** |

## What has no function

TDLib also does this without being asked, or behind an option:

| TDLib | Here | Milestone |
| ----- | ---- | --------- |
| Downloads through 2 connections to each datacenter (8 with Premium), and uploads through 4 or 8 | The same, with `ClientConfiguration::{download_connections, upload_connections}` to have more | Done |
| Sends messages again after a restart if they weren't sent | The application has to do it | 4 |
| Temporary keys for connections (`use_pfs`) | Only for the CDN | 16 |
| Finds addresses of Telegram through DNS over HTTPS and Firebase when the known ones are blocked | Only the known ones, or a proxy | 16 |
| Groups notifications, and removes them when they're read on another device | Only the updates | 16 |

## The functions

### Logging in and sessions

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getAuthorizationState` | Covered | `Client::is_authorized`, and the results of `Client::sign_in` |
| `setTdlibParameters` | Covered | `SenderPool::with_configuration`, `Client::with_configuration` |
| `setAuthenticationPhoneNumber` | Covered | `Client::request_login_code` |
| `checkAuthenticationCode`, `checkAuthenticationEmailCode` | Covered | `Client::sign_in` |
| `resendAuthenticationCode` | Covered | `Client::resend_login_code` |
| `setAuthenticationEmailAddress` | Covered | `Client::send_verify_email_code` |
| `requestQrCodeAuthentication` | Covered | `Client::export_login_token_auto_migrate` |
| `confirmQrCodeAuthentication` | Covered | `Client::accept_login_token` |
| `getAuthenticationPasskeyParameters`, `checkAuthenticationPasskey` | Covered | `Client::init_passkey_login`, `Client::finish_passkey_login` |
| `checkAuthenticationPassword` | Covered | `Client::check_password` |
| `checkAuthenticationBotToken` | Covered | `Client::bot_sign_in` |
| `logOut` | Covered | `Client::sign_out` |
| `close` | Covered | `Client::disconnect` |
| `setDatabaseEncryptionKey` | Covered | `SqliteSession::open_encrypted`, `SqliteSession::rotate_encryption_key` |
| `registerUser`, `acceptTermsOfService` | Covered | `Client::sign_up`, `Client::new_terms_of_service`, `Client::accept_terms_of_service` (feature `auth-extended`); Telegram only lets official apps sign up |
| `resetAuthenticationEmailAddress`, `requestAuthenticationPasswordRecovery`, `checkAuthenticationPasswordRecoveryCode`, `recoverAuthenticationPassword` | Missing → 8 | Recovering access |
| `checkAuthenticationPremiumPurchase`, `setAuthenticationPremiumPurchaseTransaction`, `checkAuthenticationWebToken`, `dismissWebToken`, `sendAuthenticationFirebaseSms`, `reportAuthenticationCodeMissing`, `setApplicationVerificationToken` | Missing → 16 | Only for official apps |
| `destroy` | Not applicable | The session's file belongs to the application, which can delete it |
| `getCurrentState` | Not applicable | For processes that attach to a running TDLib |
| `getPasskeyParameters`, `addLoginPasskey`, `getLoginPasskeys`, `removeLoginPasskey` | Covered | `Client::init_passkey_registration`, `Client::register_passkey`, `Client::get_passkeys`, `Client::delete_passkey` |
| `getActiveSessions` | Covered | `Client::active_sessions` |
| `terminateSession`, `terminateAllOtherSessions` | Covered | `Client::reset_session`, `Client::reset_other_sessions` |
| `confirmSession`, `toggleSessionCanAcceptCalls`, `toggleSessionCanAcceptSecretChats` | Covered | `Client::change_session_settings` |
| `setInactiveSessionTtl` | Covered | `Client::set_session_ttl` |
| `getConnectedWebsites` | Covered | `Client::web_authorizations` |
| `disconnectWebsite`, `disconnectAllWebsites` | Covered | `Client::reset_web_authorization`, `Client::reset_all_web_authorizations` |

### Password and email

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getPasswordState`, `getRecoveryEmailAddress` | Covered | `Client::cloud_password_state`, `Client::cloud_password_settings` |
| `setPassword`, `setRecoveryEmailAddress` | Partly → 8 | `Client::update_cloud_password_settings` takes raw types, so the application has to compute the new password's hash |
| `setLoginEmailAddress`, `resendLoginEmailAddressCode`, `checkLoginEmailAddressCode`, `sendEmailAddressVerificationCode`, `resendEmailAddressVerificationCode`, `checkEmailAddressVerificationCode` | Covered | `Client::send_verify_email_code`, `Client::verify_email_code` |
| `isLoginEmailAddressRequired`, `checkRecoveryEmailAddressCode`, `resendRecoveryEmailAddressCode`, `cancelRecoveryEmailAddressVerification`, `requestPasswordRecovery`, `checkPasswordRecoveryCode`, `recoverPassword`, `resetPassword`, `cancelPasswordReset` | Missing → 8 | |
| `createTemporaryPassword`, `getTemporaryPasswordState` | Missing → 14 | Needed to pay with saved cards |

### Account and profile

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getMe` | Covered | `Client::get_me` |
| `setUserPrivacySettingRules`, `getUserPrivacySettingRules` | Covered | `Client::set_privacy`, `Client::get_privacy` |
| `setReadDatePrivacySettings`, `getReadDatePrivacySettings`, `setNewChatPrivacySettings`, `getNewChatPrivacySettings`, `setGiftSettings`, `getArchiveChatListSettings`, `setArchiveChatListSettings` | Covered | `Client::set_global_privacy_settings`, `Client::global_privacy_settings` |
| `setAccountTtl`, `getAccountTtl`, `deleteAccount`, `setDefaultMessageAutoDeleteTime`, `getDefaultMessageAutoDeleteTime` | Missing → 8 | |
| `getOption`, `setOption` | Covered | Those kept by Telegram: `Client::set_online`, `Client::sensitive_content`, `Client::is_notified_of_new_contacts`, `Client::global_privacy_settings` and others to change them (feature `account-settings`); the rest are for TDLib |
| `sendPhoneNumberCode`, `resendPhoneNumberCode`, `checkPhoneNumberCode` | Missing → 8 | Changing the number, or verifying it |
| `sendPhoneNumberFirebaseSms`, `reportPhoneNumberCodeMissing`, `reportSimBindingDiagnostics` | Missing → 16 | Only for official apps |
| `setName`, `setBio`, `setUsername` | Covered | `Client::set_name`, `Client::set_bio`, `Client::set_username` |
| `setProfilePhoto`, `deleteProfilePhoto`, `setAccentColor`, `setUpgradedGiftColors`, `setProfileAccentColor`, `toggleUsernameIsActive`, `reorderActiveUsernames`, `setBirthdate`, `setMainProfileTab`, `setPersonalChat`, `setEmojiStatus` | Missing → 8 | |
| `getUserProfileAudios`, `isProfileAudio`, `addProfileAudio`, `setProfileAudioPosition`, `removeProfileAudio` | Missing → 8 | Music in the profile |
| `getThemedEmojiStatuses`, `getRecentEmojiStatuses`, `getDefaultEmojiStatuses`, `clearRecentEmojiStatuses`, `getThemedChatEmojiStatuses`, `getDefaultChatEmojiStatuses`, `getDisallowedChatEmojiStatuses` | Missing → 8 | |
| `getUserProfilePhotos` | Covered | `Client::iter_profile_photos` |
| `getUserLink`, `searchUserByToken`, `applyUnpaidMessagesToken` | Missing → 8 | Links to the profile |

### Contacts and users

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getUser`, `getBasicGroup`, `getSupergroup`, `getChat`, `createPrivateChat`, `createBasicGroupChat`, `createSupergroupChat` | Covered | `Client::resolve_peer`; there's no need to create chats before using them |
| `getUserFullInfo`, `getBasicGroupFullInfo`, `getSupergroupFullInfo` | Covered | `Client::full_user`, `Client::full_chat` |
| `addContact`, `importContacts`, `getContacts`, `removeContacts` | Covered | `Client::add_contact`, `Client::import_contacts`, `Client::contacts`, `Client::delete_contacts` |
| `searchContacts` | Missing → 4 | By name, without asking Telegram |
| `getImportedContactCount`, `changeImportedContacts`, `clearImportedContacts`, `setCloseFriends`, `getCloseFriends` | Missing → 8 | |
| `setUserPersonalProfilePhoto`, `setUserNote`, `suggestUserProfilePhoto`, `suggestUserBirthdate`, `searchUserByPhoneNumber`, `sharePhoneNumber` | Missing → 8 | |
| `setMessageSenderBlockList`, `blockMessageSenderFromReplies`, `getBlockedMessageSenders` | Covered | `Client::block`, `Client::unblock`, `Client::iter_blocked`, `Client::block_from_replies` |
| `getGroupsInCommon`, `canSendMessageToUser` | Missing → 7 | |
| `getPersonalChatHistory` | Missing → 6 | Messages of the channel in a profile |

### Lists of chats, folders and search

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `loadChats`, `getChats` | Covered | `Client::iter_dialogs` |
| `searchPublicChat` | Covered | `Client::resolve_username` |
| `searchPublicChats`, `searchChatsOnServer` | Missing → 6 | By part of the name |
| `searchChats`, `searchRecentlyFoundChats`, `addRecentlyFoundChat`, `removeRecentlyFoundChat`, `clearRecentlyFoundChats`, `getRecentlyOpenedChats` | Missing → 4 | Without asking Telegram |
| `toggleChatIsPinned`, `setPinnedChats`, `toggleChatIsMarkedAsUnread` | Covered | `Client::add_to_chat_list`, `Client::set_pinned`, `Client::set_pinned_chats`, `Client::set_marked_as_unread` |
| `getTopChats`, `removeTopChat`, `readChatList` | Missing → 6 | |
| `addChatToList` | Covered | `Client::add_to_chat_list`, `Client::set_pinned`, `Client::set_pinned_chats`, `Client::set_marked_as_unread` |
| `getChatListsToAddChat` | Missing → 7 | The archive |
| `getChatFolder`, `createChatFolder`, `editChatFolder`, `deleteChatFolder`, `reorderChatFolders` | Covered | `Client::dialog_folders`, `Client::update_dialog_folder`, `Client::delete_dialog_folder`, `Client::reorder_dialog_folders` |
| `createChatFolderInviteLink`, `checkChatFolderInviteLink`, `addChatFolderByInviteLink` | Covered | `Client::export_chatlist_invite`, `Client::check_chatlist_invite`, `Client::join_chatlist_invite` |
| `getChatFolderChatsToLeave`, `getChatFolderChatCount`, `toggleChatFolderTags`, `getRecommendedChatFolders`, `getChatFolderDefaultIconName`, `getChatsForChatFolderInviteLink`, `getChatFolderInviteLinks`, `editChatFolderInviteLink`, `deleteChatFolderInviteLink`, `getChatFolderNewChats`, `processChatFolderNewChats` | Missing → 7 | |
| `getRecommendedChats`, `getChatSimilarChats`, `getChatSimilarChatCount`, `openChatSimilarChat`, `getBotSimilarBots`, `getBotSimilarBotCount`, `openBotSimilarBot` | Missing → 7 | |

### Sending and editing messages

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `sendMessage` | Partly → 7 | `Client::send_message` with `SendOptions` and `ReplyTo`; without suggesting posts to a channel, and quotes of rich messages |
| `sendMessageAlbum` | Covered | `Client::send_album`, `Client::send_album_with_options` |
| `forwardMessages` | Covered | `Client::forward_messages`, `Client::forward_messages_with_options` |
| `deleteMessages` | Covered | `Client::delete_messages`, `Client::delete_messages_for_me` |
| `sendBotStartMessage` | Covered | `Client::start_bot` |
| `sendInlineQueryResultMessage` | Covered | `InlineResult::send_with_options` |
| `editMessageText`, `editMessageLiveLocation`, `editMessageChecklist`, `editMessageMedia`, `editMessageCaption`, `editMessageReplyMarkup` | Covered | `Client::edit_message` |
| `editInlineMessageText`, `editInlineMessageLiveLocation`, `editInlineMessageMedia`, `editInlineMessageCaption`, `editInlineMessageReplyMarkup` | Covered | `InlineSend::edit_message` |
| `getChatScheduledMessages`, `editMessageSchedulingState` | Covered | `Client::scheduled_messages`, `Client::send_scheduled_now`, `Client::edit_message` |
| `resendMessages`, `addLocalMessage`, `deleteChatReplyMarkup`, `setChatClientData` | Missing → 4 | Messages that wait to be sent and data of the application, kept after a restart |
| `setChatDraftMessage`, `clearAllDraftMessages` | Covered | `Client::save_draft`, `Client::delete_draft`, `Client::clear_all_drafts`, `Client::drafts` |
| `deleteChatMessagesByDate`, `setMessageFactCheck`, `getChatAvailableMessageSenders`, `setChatMessageSender`, `getMessageEffect` | Missing → 6 | |
| `deleteChatMessagesBySender` | Missing → 7 | |
| `toggleChatDefaultDisableNotification` | Covered | `NotifySettings` has it as `silent` |

### Reading messages

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getMessage`, `getMessages` | Covered | `Client::get_messages_by_id` |
| `getMessageLocally` | Missing → 4 | Without asking Telegram |
| `getRepliedMessage` | Covered | `Client::get_reply_to_message` |
| `getChatPinnedMessage` | Covered | `Client::get_pinned_message` |
| `getCallbackQueryMessage` | Covered | `CallbackQuery::load_message` |
| `getChatHistory`, `getChatMessageByDate` | Covered | `Client::iter_messages`, `MessageIter::offset_date` |
| `deleteChatHistory` | Covered | `Client::delete_history`, `Client::clear_history` |
| `getMessageThreadHistory` | Covered | `Client::iter_thread` |
| `getFullRichMessage`, `getMessageProperties`, `getPollOptionProperties`, `getMessageThread`, `getMessageReadDate`, `getMessageViewers`, `getMessageAuthor` | Missing → 6 | |
| `searchChatMessages` | Covered | `Client::search_messages` |
| `getChatMessageCount` | Covered | `SearchIter::total` |
| `searchMessages` | Covered | `Client::search_all_messages` |
| `searchSecretMessages`, `getSearchedForTags`, `removeSearchedForTag`, `clearSearchedForTags` | Missing → 4 | Search in what's stored |
| `searchSavedMessages`, `searchCallMessages`, `searchOutgoingDocumentMessages`, `getPublicPostSearchLimits`, `searchPublicPosts`, `searchPublicMessagesByTag`, `deleteAllCallMessages`, `searchChatRecentLocationMessages`, `getChatSparseMessagePositions`, `getChatMessageCalendar`, `getChatMessageCounts`, `getChatMessagePosition` | Missing → 6 | |
| `getMessageLink`, `getMessageEmbeddingCode` | Covered | Links to messages, and code to show them in websites: `message_link`, `message_embed_code` (feature `message-links`) |
| `getMessageLinkInfo` | Missing → 6 | |
| `viewMessages` | Covered | `Client::view_messages`, `Client::mark_as_read_until`, `Client::mark_thread_as_read` |
| `openChat`, `closeChat` | Missing → 6 | Channels that aren't joined only send updates while they're open |
| `openMessageContent` | Covered | `Client::mark_contents_as_read` |
| `listenToAudio`, `sendMessageViewMetrics` | Missing → 6 | |
| `readAllChatMentions`, `readAllForumTopicMentions` | Covered | `Client::read_mentions` |
| `readAllChatReactions`, `readAllChatPollVotes` | Missing → 6 | |
| `translateText`, `translateMessageText` | Covered | `Client::translate_texts`, `Client::translate_messages` |
| `toggleChatIsTranslatable` | Covered | `Client::toggle_peer_translations` |
| `recognizeSpeech`, `rateSpeechRecognition`, `recognizeSpeechInFile` | Covered | `Client::transcribe_audio`, `Client::rate_transcribed_audio`, `Client::transcribe_audio_file` |
| `getSpeechRecognitionLanguages`, `getSpeechRecognitionModels` | Missing → 6 | |
| `getLinkPreview`, `getWebPageInstantView` | Missing → 6 | |
| `getMessageFileType`, `getMessageImportConfirmationText`, `importMessages` | Missing → 6 | History exported from other applications |
| `sendChatAction`, `sendTextMessageDraft`, `sendRichMessageDraft`, `stopPendingMessage` | Covered | `Client::action`, `ActionSender::oneshot` |

### Text

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `parseTextEntities` | Covered | `parse_html_message`, `parse_markdown_message` |
| `parseMarkdown` | Covered | `parse_telegram_markdown` |
| `getMarkdownText` | Covered | `generate_markdown_message`, which also escapes what looks like formatting |
| `getTextEntities` | Missing → 6 | Mentions, links and others found without asking Telegram |
| `searchQuote` | Covered | `message::find_quote` |
| `getTextEmojiRanges`, `getCountryFlagEmoji`, `getFileMimeType`, `getFileExtension`, `cleanFileName`, `searchStringsByPrefix`, `getSuggestedFileName` | Not applicable | Helpers for languages without such libraries; `mime_guess` is a feature here |
| `getJsonValue`, `getJsonString`, `getThemeParametersJsonString` | Not applicable | JSON is for `serde_json` |

### Reactions, polls and checklists

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getEmojiReaction` | Covered | `Client::available_reactions` |
| `addMessageReaction`, `removeMessageReaction`, `setMessageReactions` | Covered | `Client::toggle_reaction`, `Client::send_reactions` |
| `getMessageAddedReactions` | Covered | `Client::message_reactions_list` |
| `getMessageAvailableReactions` | Covered | `Client::reactions_for`, with the lists of `Client::reaction_lists` (feature `reactions`) |
| `clearRecentReactions`, `setDefaultReactionType`, `getSavedMessagesTags`, `setSavedMessagesTagLabel` | Missing → 6 | |
| `deleteAllRecentMessageReactionsFromSender`, `deleteMessageReactionsFromSender`, `reportMessageReactions` | Missing → 7 | |
| `getChatAvailablePaidMessageReactionSenders`, `addPendingPaidMessageReaction`, `commitPendingPaidMessageReactions`, `removePendingPaidMessageReactions`, `setPaidMessageReactionType` | Missing → 14 | |
| `setPollAnswer`, `getPollVoters`, `stopPoll` | Covered | `Client::send_vote`, `Client::poll_votes`, `Client::close_poll` |
| `addChecklistTasks`, `markChecklistTasksAsDone` | Covered | `Client::append_todo_list`, `Client::toggle_todo_completed` |
| `addPollOption`, `deletePollOption` | Missing → 6 | |

### Topics

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getForumTopics`, `createForumTopic` | Covered | `Client::forum_topics`, `Client::create_forum_topic` |
| `editForumTopic`, `toggleForumTopicIsClosed`, `toggleGeneralForumTopicIsHidden` | Covered | `Client::edit_forum_topic` |
| `toggleForumTopicIsPinned`, `deleteForumTopic` | Covered | `Client::pin_forum_topic`, `Client::delete_topic_history` |
| `setForumTopicNotificationSettings` | Covered | `Client::update_notify_settings` |
| `getForumTopicHistory` | Covered | `Client::iter_thread` |
| `getForumTopicDefaultIcons`, `getForumTopic`, `getForumTopicLink`, `getForumTopicPopularIcons`, `setPinnedForumTopics`, `readAllForumTopicReactions`, `readAllForumTopicPollVotes`, `unpinAllForumTopicMessages` | Missing → 6 | |
| `loadSavedMessagesTopics` | Covered | `Client::saved_dialogs` |
| `getSavedMessagesTopicHistory`, `getSavedMessagesTopicMessageByDate`, `deleteSavedMessagesTopicHistory`, `deleteSavedMessagesTopicMessagesByDate`, `toggleSavedMessagesTopicIsPinned`, `setPinnedSavedMessagesTopics` | Missing → 6 | |
| `loadDirectMessagesChatTopics`, `getDirectMessagesChatTopic`, `getDirectMessagesChatTopicHistory`, `getDirectMessagesChatTopicMessageByDate`, `deleteDirectMessagesChatTopicHistory`, `deleteDirectMessagesChatTopicMessagesByDate`, `setDirectMessagesChatTopicIsMarkedAsUnread`, `unpinAllDirectMessagesChatTopicMessages`, `readAllDirectMessagesChatTopicReactions`, `getDirectMessagesChatTopicRevenue`, `toggleDirectMessagesChatTopicCanSendUnpaidMessages` | Missing → 6 | Messages to a channel |

### Groups and channels

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `createNewBasicGroupChat`, `createNewSupergroupChat`, `upgradeBasicGroupChatToSupergroupChat` | Covered | `Client::create_group`, `Client::create_channel`, `Client::migrate_group_to_supergroup` |
| `setChatTitle`, `setChatDescription`, `setSupergroupUsername` | Covered | `Client::edit_title`, `Client::edit_about`, `Client::edit_username` |
| `setChatPermissions`, `setChatSlowModeDelay`, `setChatAvailableReactions`, `setChatDiscussionGroup` | Covered | `Client::set_default_banned_rights`, `Client::set_slowmode_delay`, `Client::set_chat_available_reactions`, `Client::set_discussion_group` |
| `pinChatMessage` | Covered | `Client::pin_message`, `Client::pin_message_with_options` |
| `unpinChatMessage`, `unpinAllChatMessages` | Covered | `Client::unpin_message`, `Client::unpin_all_messages` |
| `joinChat`, `leaveChat` | Covered | `Client::join_chat`, `Client::leave_chat` |
| `getChatMember`, `searchChatMembers`, `getChatAdministrators`, `getSupergroupMembers` | Covered | `Client::get_permissions`, `Client::iter_participants` |
| `setChatMemberStatus`, `banChatMember` | Covered | `Client::set_admin_rights`, `Client::set_banned_rights`, `Client::kick_participant` |
| `getChatEventLog` | Covered | `Client::admin_log` |
| `addChatMember`, `addChatMembers` | Missing → 7 | |
| `deleteChat`, `checkChatUsername`, `getCreatedPublicChats`, `checkCreatedPublicChatsLimit`, `getSuitableDiscussionChats`, `getInactiveSupergroupChats`, `getSuitablePersonalChats`, `getSuitableCommunityChats` | Missing → 7 | |
| `setChatPhoto`, `setChatAccentColor`, `setChatProfileAccentColor`, `setChatMessageAutoDeleteTime`, `setChatEmojiStatus`, `toggleChatHasProtectedContent`, `processChatHasProtectedContentDisableRequest`, `toggleChatViewAsTopics`, `setChatDirectMessagesGroup`, `setChatLocation`, `toggleChatIsHiddenFromChatLists`, `setChatMemberTag`, `canTransferOwnership`, `transferChatOwnership`, `getChatOwnerAfterLeaving` | Missing → 7 | |
| `toggleSupergroupUsernameIsActive`, `disableAllSupergroupUsernames`, `reorderSupergroupActiveUsernames`, `setSupergroupStickerSet`, `setSupergroupCustomEmojiStickerSet`, `setSupergroupUnrestrictBoostCount`, `setSupergroupMainProfileTab`, `toggleSupergroupSignMessages`, `toggleSupergroupJoinToSendMessages`, `toggleSupergroupJoinByRequest`, `toggleSupergroupIsAllHistoryAvailable`, `toggleSupergroupCanHaveSponsoredMessages`, `toggleSupergroupHasAutomaticTranslation`, `toggleSupergroupHasHiddenMembers`, `toggleSupergroupHasAggressiveAntiSpamEnabled`, `toggleSupergroupIsForum`, `toggleSupergroupIsBroadcastGroup`, `reportSupergroupSpam`, `reportSupergroupAntiSpamFalsePositive` | Missing → 7 | |
| `createChatInviteLink`, `editChatInviteLink`, `revokeChatInviteLink`, `getChatInviteLinks` | Covered | `Client::export_chat_invite`, `Client::edit_chat_invite`, `Client::exported_chat_invites` |
| `getChatInviteLinkMembers`, `getChatJoinRequests`, `processChatJoinRequest` | Covered | `Client::chat_invite_importers`, `Client::hide_chat_join_request` |
| `joinChatByInviteLink` | Covered | `Client::accept_invite_link` |
| `replacePrimaryChatInviteLink`, `getChatInviteLink`, `getChatInviteLinkCounts`, `deleteRevokedChatInviteLink`, `deleteAllRevokedChatInviteLinks`, `checkChatInviteLink`, `processChatJoinRequests` | Missing → 7 | |
| `createChatSubscriptionInviteLink`, `editChatSubscriptionInviteLink` | Missing → 14 | Links that are paid each month |
| `approveSuggestedPost`, `declineSuggestedPost`, `addOffer` | Missing → 7 | Posts suggested to a channel |
| `reportChat` | Covered | `Client::report_messages` |
| `removeChatActionBar`, `markChatAsNotSpam`, `reportChatPhoto` | Missing → 7 | |

### Notifications

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `setChatNotificationSettings`, `getScopeNotificationSettings`, `setScopeNotificationSettings` | Covered | `Client::update_notify_settings`, `Client::get_notify_settings` |
| `getSavedNotificationSound`, `getSavedNotificationSounds`, `addSavedNotificationSound`, `removeSavedNotificationSound` | Covered | `Client::saved_sounds`, `Client::upload_sound`, `Client::save_sound`, `Client::remove_saved_sound` |
| `getChatNotificationSettingsExceptions`, `setReactionNotificationSettings`, `resetAllNotificationSettings` | Missing → 8 | |
| `removeNotification`, `removeNotificationGroup` | Missing → 16 | Groups of notifications made from updates |
| `registerDevice`, `processPushNotification`, `getPushReceiverId` | Missing → 16 | Push notifications |

### Files

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `downloadFile`, `getFileDownloadedPrefixSize`, `cancelDownloadFile` | Covered | `Client::iter_download`, `Client::download_media`, `Client::download_resumable`, `TransferCancel::cancel` |
| `preliminaryUploadFile`, `cancelPreliminaryUploadFile` | Covered | `Client::upload_file`, `Client::upload_stream` |
| `getFile` | Not applicable | Files have no numbers here, a `Downloadable` says where one is |
| `getRemoteFile` | Missing → 9 | Identifiers of files as text, as those of bots |
| `writeGeneratedFilePart`, `setFileGenerationProgress`, `finishFileGeneration`, `readFilePart` | Not applicable | For processes that can't share memory with TDLib; `Client::upload_stream` reads from anything |
| `deleteFile` | Covered | `FileCache::remove` (feature `file-cache`) |
| `addFileToDownloads`, `toggleDownloadIsPaused`, `toggleAllDownloadsArePaused`, `removeFileFromDownloads`, `removeAllFilesFromDownloads`, `searchFileDownloads` | Missing → 9 | A list of downloads that continues after a restart |
| `getStorageStatistics`, `getStorageStatisticsFast`, `optimizeStorage` | Covered | `FileCache::statistics` by kind and chat, `FileCache::clean` with `CacheLimits` (feature `file-cache`) |
| `getDatabaseStatistics` | Missing → 4 | |
| `setNetworkType` | Covered | `SenderPoolHandle::reconnect` |
| `getNetworkStatistics`, `addNetworkStatistics`, `resetNetworkStatistics`, `getAutoDownloadSettingsPresets`, `setAutoDownloadSettings`, `getAutosaveSettings`, `setAutosaveSettings`, `clearAutosaveSettingsExceptions` | Missing → 9 | |
| `getMapThumbnailFile` | Missing → 9 | |

### Stickers, emoji and backgrounds

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getInstalledStickerSets`, `getStickerSet`, `getStickerSetName`, `searchStickerSet`, `getRecentStickers`, `getSavedAnimations` | Covered | `Client::installed_sticker_sets`, `Client::sticker_set`, `Client::recent_stickers`, `Client::saved_gifs` |
| `getStickerOutline`, `getStickerOutlineSvgPath`, `getStickers`, `getAllStickerEmojis`, `searchStickers`, `getGreetingStickers`, `getPremiumStickers`, `getArchivedStickerSets`, `getTrendingStickerSets`, `getAttachedStickerSets`, `searchInstalledStickerSets`, `searchStickerSets`, `changeStickerSet`, `viewTrendingStickerSets`, `reorderInstalledStickerSets`, `addRecentSticker`, `removeRecentSticker`, `clearRecentStickers`, `getFavoriteStickers`, `addFavoriteSticker`, `removeFavoriteSticker`, `getStickerEmojis`, `searchEmojis`, `getKeywordEmojis`, `getEmojiCategories`, `getAnimatedEmoji`, `getEmojiSuggestionsUrl`, `getCustomEmojiStickers`, `getDefaultChatPhotoCustomEmojiStickers`, `getDefaultProfilePhotoCustomEmojiStickers`, `getDefaultBackgroundCustomEmojiStickers`, `addSavedAnimation`, `removeSavedAnimation`, `clickAnimatedEmojiMessage`, `getCustomEmojiReactionAnimations` | Missing → 9 | |
| `uploadStickerFile`, `getSuggestedStickerSetName`, `checkStickerSetName`, `createNewStickerSet`, `addStickerToSet`, `replaceStickerInSet`, `setStickerSetThumbnail`, `setCustomEmojiStickerSetThumbnail`, `setStickerSetTitle`, `deleteStickerSet`, `setStickerPositionInSet`, `removeStickerFromSet`, `setStickerEmojis`, `setStickerKeywords`, `setStickerMaskPosition`, `getOwnedStickerSets` | Missing → 9 | Creating sticker sets |
| `setChatBackground`, `deleteChatBackground`, `getGiftChatThemes`, `setChatTheme`, `getBackgroundUrl`, `searchBackground`, `setDefaultBackground`, `deleteDefaultBackground`, `getInstalledBackgrounds`, `removeInstalledBackground`, `resetInstalledBackgrounds`, `getProfileShareThemeBackdrops`, `setProfileShareTheme` | Missing → 16 | |

### Bots

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getInlineQueryResults`, `answerInlineQuery` | Covered | `Client::inline_query`, `InlineQuery::answer` |
| `answerGuestQuery`, `answerCallbackQuery` | Covered | `GuestChatQuery::answer`, `CallbackQuery::answer` |
| `getCallbackQueryAnswer` | Partly → 10 | `Client::answer_callback_query`; not for buttons that ask for the password |
| `shareUsersWithBot`, `shareChatWithBot`, `savePreparedInlineMessage`, `getPreparedInlineMessage`, `savePreparedKeyboardButton`, `getPreparedKeyboardButton`, `getGrossingWebAppBots`, `searchWebApp`, `getWebAppPlaceholder`, `getWebAppLinkUrl`, `getMainWebApp`, `getWebAppUrl`, `getGuardBotWebAppUrl`, `sendWebAppData`, `openWebApp`, `closeWebApp`, `answerWebAppQuery`, `checkWebAppFileDownload`, `answerChatJoinRequestQuery` | Missing → 10 | |
| `getLoginUrlInfo`, `getLoginUrl`, `getOauthLinkInfo`, `checkOauthRequestMatchCode`, `acceptOauthRequest`, `declineOauthRequest` | Missing → 10 | Signing in to websites |
| `answerShippingQuery`, `answerPreCheckoutQuery`, `setGameScore`, `setInlineGameScore`, `getGameHighScores`, `getInlineGameHighScores`, `getPaymentForm`, `validateOrderInfo`, `sendPaymentForm`, `getPaymentReceipt`, `getSavedOrderInfo`, `deleteSavedOrderInfo`, `deleteSavedCredentials`, `createInvoiceLink`, `refundStarPayment`, `getBankCardInfo` | Missing → 10 | Payments and games |
| `getAttachmentMenuBot`, `toggleBotIsAddedToAttachmentMenu`, `getOwnedBots`, `toggleBotCanManageEmojiStatus`, `setUserEmojiStatus` | Missing → 10 | |
| `setCommands`, `deleteCommands`, `getCommands`, `setMenuButton`, `getMenuButton`, `setDefaultGroupAdministratorRights`, `setDefaultChannelAdministratorRights`, `canBotSendMessages`, `allowBotToSendMessages`, `sendWebAppCustomRequest`, `getBotMediaPreviews`, `getBotMediaPreviewInfo`, `addBotMediaPreview`, `editBotMediaPreview`, `reorderBotMediaPreviews`, `deleteBotMediaPreviews`, `checkBotUsername`, `createBot`, `getManagedBotToken`, `getManagedBotAccessSettings`, `setManagedBotAccessSettings`, `inviteUsersToBot`, `setBotSettings`, `setBotName`, `getBotName`, `setBotProfilePhoto`, `addBotSecondaryUsername`, `deleteBotSecondaryUsername`, `toggleBotUsernameIsActive`, `reorderBotActiveUsernames`, `setBotInfoDescription`, `getBotInfoDescription`, `setBotInfoShortDescription`, `getBotInfoShortDescription`, `setMessageSenderBotVerification`, `removeMessageSenderBotVerification`, `setBotUpdatesStatus`, `sendCustomRequest`, `answerCustomQuery` | Missing → 10 | |
| `getRecentInlineBots`, `searchHashtags`, `removeRecentHashtag` | Missing → 4 | What was used lately |

### Business

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getBusinessConnection`, `sendBusinessMessage`, `sendBusinessMessageAlbum`, `editBusinessMessageText`, `editBusinessMessageLiveLocation`, `editBusinessMessageChecklist`, `editBusinessMessageMedia`, `editBusinessMessageCaption`, `editBusinessMessageReplyMarkup`, `stopBusinessPoll`, `setBusinessMessageIsPinned`, `readBusinessMessage`, `deleteBusinessMessages`, `editBusinessStory`, `deleteBusinessStory`, `setBusinessAccountName`, `setBusinessAccountBio`, `setBusinessAccountProfilePhoto`, `setBusinessAccountUsername`, `setBusinessAccountGiftSettings`, `getBusinessAccountStarAmount`, `transferBusinessAccountStars`, `checkQuickReplyShortcutName`, `loadQuickReplyShortcuts`, `setQuickReplyShortcutName`, `deleteQuickReplyShortcut`, `reorderQuickReplyShortcuts`, `loadQuickReplyShortcutMessages`, `deleteQuickReplyShortcutMessages`, `addQuickReplyShortcutMessage`, `addQuickReplyShortcutInlineQueryResultMessage`, `addQuickReplyShortcutMessageAlbum`, `readdQuickReplyShortcutMessages`, `editQuickReplyMessage`, `sendQuickReplyShortcutMessages` | Missing → 11 | |
| `setBusinessLocation`, `setBusinessOpeningHours`, `setBusinessGreetingMessageSettings`, `setBusinessAwayMessageSettings`, `setBusinessStartPage`, `getBusinessConnectedBot`, `setBusinessConnectedBot`, `confirmBusinessConnectedBot`, `deleteBusinessConnectedBot`, `toggleBusinessConnectedBotChatIsPaused`, `removeBusinessConnectedBotFromChat`, `getBusinessChatLinks`, `createBusinessChatLink`, `editBusinessChatLink`, `deleteBusinessChatLink`, `getBusinessChatLinkInfo`, `getTimeZones`, `getBusinessFeatures` | Missing → 11 | |

### Secret chats

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getSecretChat`, `createSecretChat`, `createNewSecretChat`, `closeSecretChat` | Missing → 3 | |

### Calls

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `createCall`, `acceptCall` | Partly → 5 | `Client::request_call`, `Client::accept_call`, `Client::confirm_call`; the application has to compute the keys and their emoji |
| `sendCallSignalingData`, `discardCall`, `sendCallRating`, `sendCallDebugInformation` | Covered | `Client::send_call_signaling_data`, `Client::discard_call`, `Client::set_call_rating`, `Client::save_call_debug` |
| `sendCallLog`, `getCallPacketRecoveryModel` | Missing → 12 | |
| `createVideoChat`, `joinVideoChat`, `leaveGroupCall`, `endGroupCall`, `getGroupCall` | Covered | `Client::create_group_call`, `Client::join_group_call`, `Client::leave_group_call`, `Client::discard_group_call`, `Client::get_group_call` |
| `getVideoChatRtmpUrl`, `replaceVideoChatRtmpUrl`, `getLiveStoryRtmpUrl`, `replaceLiveStoryRtmpUrl` | Covered | `Client::get_group_call_stream_rtmp_url` |
| `setVideoChatTitle`, `inviteVideoChatParticipants`, `getVideoChatInviteLink` | Covered | `Client::edit_group_call_title`, `Client::invite_to_group_call`, `Client::export_group_call_invite` |
| `toggleVideoChatMuteNewParticipants`, `toggleGroupCallAreMessagesAllowed`, `revokeGroupCallInviteLink`, `setGroupCallPaidMessageStarCount` | Covered | `Client::toggle_group_call_settings` |
| `startGroupCallRecording`, `endGroupCallRecording` | Covered | `Client::toggle_group_call_record` |
| `toggleGroupCallScreenSharingIsPaused`, `toggleGroupCallIsMyVideoPaused`, `toggleGroupCallIsMyVideoEnabled`, `toggleGroupCallParticipantIsMuted`, `setGroupCallParticipantVolumeLevel`, `toggleGroupCallParticipantIsHandRaised` | Covered | `Client::edit_group_call_participant` |
| `getGroupCallParticipants`, `loadGroupCallParticipants` | Covered | `Client::get_group_call_participants` |
| `createGroupCall`, `joinGroupCall`, `inviteGroupCallParticipant`, `declineGroupCallInvitation`, `banGroupCallParticipants`, `encryptGroupCallData`, `decryptGroupCallData` | Missing → 5 | Calls with end-to-end encryption |
| `getVideoChatAvailableParticipants`, `setVideoChatDefaultParticipant`, `startScheduledVideoChat`, `toggleVideoChatEnabledStartNotification`, `joinLiveStory`, `startGroupCallScreenSharing`, `endGroupCallScreenSharing`, `getLiveStoryStreamer`, `getLiveStoryAvailableMessageSenders`, `setLiveStoryMessageSender`, `sendGroupCallMessage`, `addPendingLiveStoryReaction`, `commitPendingLiveStoryReactions`, `removePendingLiveStoryReactions`, `deleteGroupCallMessages`, `deleteGroupCallMessagesBySender`, `getLiveStoryTopDonors`, `getGroupCallStreams`, `getGroupCallStreamSegment`, `setGroupCallParticipantIsSpeaking` | Missing → 12 | Live stories, screen sharing and messages in calls |

### Stories

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getStory`, `canPostStory` | Covered | `Client::get_stories_by_id`, `Client::can_send_story` |
| `postStory` | Partly → 12 | `Client::send_story`; without areas and music |
| `editStory`, `editStoryCover`, `setStoryPrivacySettings`, `deleteStory` | Covered | `Client::edit_story`, `Client::delete_stories` |
| `toggleStoryIsPostedToChatPage`, `loadActiveStories`, `setChatActiveStoriesList` | Covered | `Client::toggle_stories_pinned`, `Client::get_all_stories`, `Client::toggle_peer_stories_hidden` |
| `getChatActiveStories`, `getChatPostedToChatPageStories`, `getChatArchivedStories`, `getChatStoryAlbums` | Covered | `Client::get_peer_stories`, `Client::get_pinned_stories`, `Client::get_stories_archive`, `Client::get_story_albums` |
| `openStory`, `setStoryReaction`, `getStoryInteractions`, `activateStoryStealthMode` | Covered | `Client::read_stories`, `Client::increment_story_views`, `Client::send_story_reaction`, `Client::get_story_views_list`, `Client::activate_stories_stealth_mode` |
| `closeStory` | Not applicable | TDLib asks for the views of a story while it's open; here the application asks when it wants |
| `getChatsToPostStories`, `startLiveStory`, `editStoryMusic`, `getStoryNotificationSettingsExceptions`, `setChatPinnedStories`, `getStoryAvailableReactions`, `getChatStoryInteractions`, `reportStory`, `getStoryAlbumStories`, `createStoryAlbum`, `reorderStoryAlbums`, `deleteStoryAlbum`, `setStoryAlbumName`, `addStoryAlbumStories`, `removeStoryAlbumStories`, `reorderStoryAlbumStories`, `getCurrentWeather`, `searchPublicStoriesByTag`, `searchPublicStoriesByLocation`, `searchPublicStoriesByVenue` | Missing → 12 | |

### Communities, newsfeed and newer parts of the API

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `setCommunityName`, `setCommunityPermissions`, `setCommunityNotificationSettings` | Covered | `Client::edit_title`, `Client::set_default_banned_rights`, `Client::update_notify_settings` |
| `setCommunityMemberAdministratorRights`, `getCommunityAdministrators`, `getCommunityBannedMembers` | Covered | `Client::set_admin_rights`, `ParticipantIter::filter` |
| `getCommunityFullInfo`, `getJoinedCommunities`, `createCommunity`, `setCommunityPhoto`, `addCommunityChat`, `removeCommunityChat`, `getCommunityAddChatRequests`, `processCommunityAddChatRequest`, `processCommunityAddChatRequests`, `toggleCommunityAreChatsCollapsed`, `toggleCommunityMemberIsBanned`, `getCommunityMemberChats`, `deleteCommunity` | Missing → 13 | |
| `getNewsfeed`, `readNewsfeed`, `getRecommendedNewsfeed`, `searchRecommendedNewsfeed`, `getNewsfeedInterestCategories`, `setNewsfeedInterestCategories`, `setNewsfeedSources`, `setNewsfeedRecommendedTabSelected`, `setNewsfeedExpandedView`, `setRecommendedNewsfeedTranslationSettings`, `getNewsfeedHiddenChats`, `setNewsfeedChatIsHidden`, `translateNewsfeedMessages`, `setNewsfeedMessageInterest`, `sendNewsfeedEvent` | Missing → 13 | |
| `createTextCompositionStyle`, `editTextCompositionStyle`, `deleteTextCompositionStyle`, `searchTextCompositionStyle`, `getTextCompositionStyleExample`, `addTextCompositionStyle`, `removeTextCompositionStyle`, `translateRichMessage`, `translateMessageRichMessage`, `summarizeMessage`, `composeTextWithAi`, `composeRichMessageWithAi`, `createRichMessageWithAi`, `fixTextWithAi`, `fixRichMessageWithAi`, `fixRecognizedTextWithAi`, `fixRecognizedRichMessageWithAi`, `setChatTextCompositionParameters` | Missing → 13 | Writing with artificial intelligence |
| `sendEphemeralMessage`, `deleteEphemeralMessage`, `editEphemeralMessage`, `editEphemeralMessageCaption`, `replyToCallbackQueryWithEphemeralMessage`, `deleteMessageEphemeralContent`, `loadChatWelcomeMessages`, `addChatWelcomeMessage`, `editChatWelcomeMessage`, `deleteChatWelcomeMessage`, `deleteAllChatWelcomeMessages` | Missing → 13 | Messages that only one person sees |
| `editMessageWidgetData`, `editInlineMessageWidgetData`, `editWidgetData`, `editBotProfileWidgetData`, `editBotProfileWidgetChatData`, `answerWidgetQuery`, `getWidgetQueryAnswer`, `getWidgetPublicData`, `getBotProfileWidgetQueryAnswer`, `getBotProfileWidgetPublicData` | Missing → 13 | Widgets of bots |

### Gifts, Stars, Premium, advertisements and statistics

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getAvailableGifts`, `canSendGift`, `sendGift`, `getGiftAuctionState`, `getGiftAuctionAcquiredGifts`, `openGiftAuction`, `closeGiftAuction`, `placeGiftAuctionBid`, `increaseGiftAuctionBid`, `sellGift`, `deleteGift`, `toggleGiftIsSaved`, `setPinnedGifts`, `toggleChatGiftNotifications`, `getGiftUpgradePreview`, `getUpgradedGiftVariants`, `upgradeGift`, `buyGiftUpgrade`, `craftGift`, `transferGift`, `dropGiftOriginalDetails`, `sendResoldGift`, `sendGiftPurchaseOffer`, `processGiftPurchaseOffer`, `sendGiftOnChainPurchaseOffer`, `cancelGiftOnChainPurchaseOffer`, `acceptGiftOnChainPurchaseOffer`, `declineGiftOnChainPurchaseOffer`, `getGiftOnChainPurchaseTransaction`, `getGiftOnChainListingTransaction`, `getGiftOnChainDelistingTransaction`, `getReceivedGifts`, `getReceivedGift`, `getGiftsForCrafting`, `getUpgradedGift`, `getUpgradedGiftValueInfo`, `getGiftMintingUrl`, `mintGift`, `getUpgradedGiftDepositInfo`, `displayUpgradedGift`, `getUpgradedGiftsPromotionalAnimation`, `setGiftResalePrice`, `searchGiftsForResale`, `getGiftCollections`, `createGiftCollection`, `reorderGiftCollections`, `deleteGiftCollection`, `setGiftCollectionName`, `addGiftCollectionGifts`, `removeGiftCollectionGifts`, `reorderGiftCollectionGifts`, `getUpgradedGiftEmojiStatuses`, `getCollectibleItemInfo` | Missing → 14 | |
| `getPaidMessageRevenue`, `allowUnpaidMessagesFromUser`, `setChatPaidMessageStarCount`, `getStakeDiceState` | Missing → 14 | |
| `getChatBoostLevelFeatures`, `getChatBoostFeatures`, `getAvailableChatBoostSlots`, `getChatBoostStatus`, `boostChat`, `getChatBoostLink`, `getChatBoostLinkInfo`, `getChatBoosts`, `getUserChatBoosts` | Missing → 14 | |
| `getChatSponsoredMessages`, `clickChatSponsoredMessage`, `reportChatSponsoredMessage`, `getVideoMessageAdvertisements`, `viewVideoMessageAdvertisement`, `clickVideoMessageAdvertisement`, `reportVideoMessageAdvertisement`, `getNewsfeedSponsoredMessages`, `viewNewsfeedSponsoredMessage`, `clickNewsfeedSponsoredMessage`, `reportNewsfeedSponsoredMessage`, `toggleHasSponsoredMessagesEnabled` | Covered | `Client::{sponsored_messages, sponsored_messages_in_video, sponsored_messages_in_feed}` to find them, and `Client::{view_sponsored_message, click_sponsored_message, report_sponsored_message, show_sponsored_messages}` for all of them (feature `sponsored`) |
| `getSearchSponsoredChats`, `viewSponsoredChat`, `openSponsoredChat`, `reportSponsoredChat` | Missing → 14 | |
| `getChatRevenueStatistics`, `getChatRevenueWithdrawalUrl`, `getChatRevenueTransactions`, `getTonTransactions`, `getStarRevenueStatistics`, `getStarWithdrawalUrl`, `getStarAdAccountUrl`, `getGramRevenueStatistics`, `getGramWithdrawalUrl`, `withdrawGrams` | Missing → 14 | |
| `getChatStatistics`, `getMessageStatistics`, `getMessagePublicForwards`, `getStoryStatistics`, `getStatisticalGraph`, `getStoryPublicForwards`, `getPollVoteStatistics` | Missing → 14 | |
| `getPremiumLimit`, `getPremiumFeatures`, `getPremiumStickerExamples`, `getPremiumInfoSticker`, `viewPremiumFeature`, `clickPremiumSubscriptionButton`, `getPremiumState`, `getPremiumGiftPaymentOptions`, `getPremiumGiveawayPaymentOptions`, `checkPremiumGiftCode`, `applyPremiumGiftCode`, `giftPremiumWithStars`, `launchPrepaidGiveaway`, `getGiveawayInfo`, `getStarPaymentOptions`, `getStarGiftPaymentOptions`, `getStarGiveawayPaymentOptions`, `getStarTransactions`, `getStarSubscriptions`, `editStarSubscription`, `editUserStarSubscription`, `reuseStarSubscription`, `setChatAffiliateProgram`, `searchChatAffiliateProgram`, `searchAffiliatePrograms`, `connectAffiliateProgram`, `disconnectAffiliateProgram`, `getConnectedAffiliateProgram`, `getConnectedAffiliatePrograms` | Missing → 14 | |
| `canPurchaseFromStore`, `assignStoreTransaction` | Missing → 16 | Only for official apps |

### TON wallet and Passport

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getTonWalletTransactions`, `getTonWalletTransaction`, `getTonWalletTransactionByMsgHash`, `loadTonWalletState`, `loadTonWalletGaslessTransfersInfo`, `checkWalletBotBalance`, `getUserTonWalletAddresses`, `createUserTonWallet`, `getAddressTonWallet`, `getTonWalletSecretPhrase`, `getTonWalletOwnershipProofChallenge`, `enableTonWalletBackup`, `disableTonWalletBackup`, `disableTonWalletBackupWithProof`, `sendTonWalletTransfer`, `sendTonWalletTransaction`, `deleteTonWallet`, `replaceTonWallet`, `getCurrencyExchangeRates`, `getTonWalletNfts`, `getTonWalletCardBackgroundGiftCollectionNames`, `setTonWalletCardStickers`, `getTonWalletStakingInfo`, `getTonWalletStakeTransaction`, `getTonWalletUnstakeTransaction`, `getTonConnectSessions`, `createTonConnectSession`, `setTonConnectSessionWalletClientId`, `sendTonConnectSessionConnectResult`, `getTonConnectSessionPendingRequests`, `getTonConnectDAppPendingRequests`, `claimTonConnectRequest`, `answerTonConnectRequest`, `getTonConnectSessionNextEventId`, `disconnectTonConnectSession`, `getOnRampProviders`, `getOnRampProviderBaseCurrencies`, `getOnRampPaymentAvailability`, `getOnRampPaymentLimits`, `getOnRampPaymentQuote`, `createOnRampPaymentSession`, `sendTonCenterApiRequest`, `getTonCenterStreamingApiUrl` | Missing → 15 | |
| `getPassportElement`, `getAllPassportElements`, `setPassportElement`, `deletePassportElement`, `setPassportElementErrors`, `getPreferredCountryLanguage`, `getPassportAuthorizationForm`, `getPassportAuthorizationFormAvailableElements`, `sendPassportAuthorizationForm` | Missing → 15 | |

### Network and proxies

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `addProxy`, `editProxy`, `enableProxy`, `disableProxy`, `removeProxy`, `getProxies` | Covered | `ConnectionParams::proxy_url`, `ProxyPool::{new, replace}`, `SenderPoolHandle::reconnect` |
| `pingProxy` | Covered | `ping_proxy` |
| `processWebProxyCarrierMessage`, `reportWebProxyCarrierError` | Missing → 16 | Proxies that are a web page |

### Support for applications

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `getInternalLink`, `getInternalLinkType` | Partly → 16 | `Client::parse_invite_link`, `QrLoginToken::login_url`, `Client::export_story_link`; not the other kinds of links |
| `getExternalLinkInfo`, `getExternalLink`, `getLinkWebBrowserType`, `changeWebBrowserSettings`, `addWebBrowserSettingsException`, `removeWebBrowserSettingsException`, `removeAllWebBrowserSettingsExceptions`, `getDeepLinkInfo`, `getRecentlyVisitedTMeUrls` | Missing → 16 | |
| `getLocalizationTargetInfo`, `getLanguagePackInfo`, `getLanguagePackStrings`, `synchronizeLanguagePack`, `addCustomServerLanguagePack`, `setCustomLanguagePack`, `editCustomLanguagePackInfo`, `setCustomLanguagePackString`, `deleteLanguagePack`, `getLanguagePackString` | Missing → 16 | Texts of the interface |
| `getCountryCode` | Covered | `Client::nearest_dc` |
| `getCountries`, `getCountry`, `getPhoneNumberInfo`, `getPhoneNumberInfoSync` | Missing → 16 | |
| `hideSuggestedAction`, `hideContactCloseBirthdays`, `getSupportUser`, `getApplicationConfig`, `saveApplicationLogEvent`, `getApplicationDownloadLink` | Missing → 16 | |
| `getUserSupportInfo`, `setUserSupportInfo`, `getSupportName` | Missing → 16 | Only for Telegram's support |

### TDLib itself

| Functions of TDLib | Status | Here, or what is missing |
| ------------------ | ------ | ------------------------ |
| `setAlarm` | Not applicable | `tokio::time::sleep` |
| `setLogStream`, `getLogStream`, `setLogVerbosityLevel`, `getLogVerbosityLevel`, `getLogTags`, `setLogTagVerbosityLevel`, `getLogTagVerbosityLevel`, `addLogMessage` | Not applicable | The logs are `tracing` events, for the application's subscriber |
| `testCallEmpty`, `testCallString`, `testCallBytes`, `testCallVectorInt`, `testCallVectorIntObject`, `testCallVectorString`, `testCallVectorStringObject`, `testSquareInt`, `testNetwork`, `testProxy`, `testGetDifference`, `testUseUpdate`, `testReturnError` | Not applicable | Tests of TDLib's bindings |
