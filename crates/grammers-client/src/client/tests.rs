// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Tests of the methods in the files of this module, against a server in the same machine.

use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use grammers_crypto::dh::modpow_u32;
use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerInfo, PeerKind, PeerRef, UpdateState};
use grammers_session::updates::State;
use grammers_tl_types::{self as tl, Deserializable, Identifiable, Serializable};

use crate::client::{PasswordToken, SignInError};
use crate::media::{InputMedia, InputVideo, Uploaded};
use crate::message::{
    ForwardOptions, InputMessage, InputRichMessage, Message, PinOptions, ReplyTo, SendOptions,
};
use crate::peer::{Role, User};
use crate::test_server::{self, DH_PRIME, HOME_DC, OTHER_DC, SELF_ID, message, messages_slice};
use crate::update::Update;

const CHAT: i64 = 10;

pub(super) fn chat() -> PeerRef {
    PeerId::chat_unchecked(CHAT).to_ambient_ref()
}

#[tokio::test]
async fn search_messages_returns_those_sent_in_the_same_second() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::messages::Search::from_boxed_bytes(request).unwrap();
        messages_slice(
            (1..=250)
                .rev()
                .filter(|&id| request.offset_id == 0 || id < request.offset_id)
                .map(|id| message(id, PeerId::chat_unchecked(CHAT), 1000, "same"))
                .filter(|_| request.max_date == 0 || 1000 < request.max_date)
                .take(request.limit as usize)
                .collect(),
        )
    })
    .await;

    let mut search = client.search_messages(chat());
    let mut ids = Vec::new();
    while let Some(message) = search.next().await.unwrap() {
        ids.push(message.id());
    }
    assert_eq!(ids, (1..=250).rev().collect::<Vec<_>>());
}

#[tokio::test]
async fn search_all_messages_returns_those_with_low_ids() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::messages::SearchGlobal::from_boxed_bytes(request).unwrap();
        // Every message is from a different chat, so all have the same ID, and are only sorted by
        // date.
        messages_slice(
            (1..=250)
                .rev()
                .filter(|&date| request.offset_rate == 0 || date < request.offset_rate)
                .map(|date| message(1, PeerId::chat_unchecked(date.into()), date, "first"))
                .take(request.limit as usize)
                .collect(),
        )
    })
    .await;

    let mut search = client.search_all_messages();
    let mut dates = Vec::new();
    while let Some(message) = search.next().await.unwrap() {
        dates.push(message.date_timestamp());
    }
    assert_eq!(dates, (1..=250).rev().collect::<Vec<_>>());
}

#[tokio::test]
async fn refetch_updates_the_message() {
    let mut requests = 0;
    let client = test_server::client(move |_, _| {
        requests += 1;
        messages_slice(match requests {
            1 => vec![message(5, PeerId::chat_unchecked(CHAT), 1, "old")],
            2 => vec![message(5, PeerId::chat_unchecked(CHAT), 1, "new")],
            _ => vec![
                tl::types::MessageEmpty {
                    id: 5,
                    peer_id: None,
                }
                .into(),
            ],
        })
    })
    .await;
    let mut messages = client.get_messages_by_id(chat(), &[5]).await.unwrap();
    let mut message = messages.pop().unwrap().unwrap();
    assert_eq!(message.text(), "old");

    message.refetch().await.unwrap();
    assert_eq!(message.text(), "new");

    // Once it's deleted, the last contents are kept.
    assert!(message.refetch().await.is_err());
    assert_eq!(message.text(), "new");
}

#[tokio::test]
async fn forward_messages_maps_each_message() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::messages::ForwardMessages::from_boxed_bytes(request).unwrap();
        // The first one was deleted, so it's not forwarded.
        let updates: tl::enums::Updates = tl::types::Updates {
            updates: vec![
                tl::types::UpdateMessageId {
                    id: 72,
                    random_id: request.random_id[1],
                }
                .into(),
                tl::types::UpdateNewMessage {
                    message: message(72, PeerId::chat_unchecked(CHAT), 1, "second"),
                    pts: 1,
                    pts_count: 1,
                }
                .into(),
            ],
            users: vec![],
            chats: vec![],
            date: 1,
            seq: 0,
        }
        .into();
        Ok(updates.to_bytes())
    })
    .await;

    let messages = client
        .forward_messages(chat(), &[1, 2], chat())
        .await
        .unwrap();

    let ids = messages
        .into_iter()
        .map(|message| message.map(|message| message.id()));
    assert_eq!(ids.collect::<Vec<_>>(), [None, Some(72)]);
}

#[tokio::test]
async fn unexpected_responses_have_no_messages() {
    let client = test_server::client(|_, _| Ok(tl::enums::Updates::TooLong.to_bytes())).await;

    let messages = client.forward_messages(chat(), &[1], chat()).await.unwrap();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].is_none());
}

#[tokio::test]
async fn messages_with_yourself_can_be_found() {
    let myself = PeerId::user_unchecked(SELF_ID);
    let client = test_server::client(move |_, request| {
        if tl::functions::messages::SendMessage::from_boxed_bytes(request).is_ok() {
            let updates: tl::enums::Updates = tl::types::UpdateShortSentMessage {
                out: true,
                id: 5,
                pts: 1,
                pts_count: 1,
                date: 1,
                media: None,
                entities: None,
                ttl_period: None,
            }
            .into();
            Ok(updates.to_bytes())
        } else {
            messages_slice(vec![message(5, myself, 1, "note")])
        }
    })
    .await;
    let peer = PeerId::self_user().to_ambient_ref();

    let note = InputMessage::new()
        .text("note")
        .options(SendOptions::new().effect(8));
    let sent = client.send_message(peer, note).await.unwrap();
    assert_eq!(sent.peer_id(), myself);
    let tl::enums::Message::Message(raw) = &sent.raw else {
        panic!("unexpected message: {:?}", sent.raw)
    };
    assert_eq!(raw.effect, Some(8));

    let found = client.get_messages_by_id(peer, &[5]).await.unwrap();
    assert_eq!(found[0].as_ref().unwrap().text(), "note");
    let pinned = client.get_pinned_message(peer).await.unwrap();
    assert_eq!(pinned.unwrap().text(), "note");
}

fn user(id: i64) -> tl::enums::User {
    let mut user = tl::types::User::CONSTRUCTOR_ID.to_bytes();
    user.extend([0; 8]); // flags
    user.extend(id.to_bytes());
    tl::enums::User::from_bytes(&user).unwrap()
}

#[tokio::test]
async fn participants_of_a_forbidden_chat_can_be_counted_again() {
    let client = test_server::client(|_, _| {
        let mut chat = tl::types::ChatFull::CONSTRUCTOR_ID.to_bytes();
        chat.extend([0; 4]); // flags
        chat.extend(CHAT.to_bytes());
        chat.extend("".to_owned().to_bytes());
        let participants: tl::enums::ChatParticipants = tl::types::ChatParticipantsForbidden {
            chat_id: CHAT,
            self_participant: Some(
                tl::types::ChatParticipant {
                    user_id: SELF_ID,
                    inviter_id: 1,
                    date: 1,
                    rank: None,
                }
                .into(),
            ),
        }
        .into();
        chat.extend(participants.to_bytes());
        chat.extend(tl::types::PeerNotifySettings::CONSTRUCTOR_ID.to_bytes());
        chat.extend([0; 4]); // flags
        let full: tl::enums::messages::ChatFull = tl::types::messages::ChatFull {
            full_chat: tl::enums::ChatFull::from_bytes(&chat).unwrap(),
            chats: vec![],
            users: vec![user(SELF_ID)],
        }
        .into();
        Ok(full.to_bytes())
    })
    .await;

    let mut participants = client.iter_participants(chat());
    assert_eq!(participants.total().await.unwrap(), 1);
    assert_eq!(participants.total().await.unwrap(), 1);
    let participant = participants.next().await.unwrap().unwrap();
    assert_eq!(participant.peer.id(), PeerId::user_unchecked(SELF_ID));
    assert!(participants.next().await.unwrap().is_none());
}

#[tokio::test]
async fn participants_can_be_channels() {
    // The first 250 are channels, but there's nothing known about more than a page of them, nor
    // about the first user.
    const COUNT: i64 = 260;
    let client = test_server::client(|_, request| {
        let request = tl::functions::channels::GetParticipants::from_boxed_bytes(request).unwrap();
        let ids = (1..=COUNT)
            .skip(request.offset as usize)
            .take(request.limit as usize);
        let mut rights = tl::types::ChatBannedRights::CONSTRUCTOR_ID.to_bytes();
        rights.extend([0; 8]); // flags and date
        let rights = tl::enums::ChatBannedRights::from_bytes(&rights).unwrap();
        let answer: tl::enums::channels::ChannelParticipants =
            tl::types::channels::ChannelParticipants {
                count: COUNT as i32,
                participants: ids
                    .clone()
                    .map(|id| {
                        let peer = if id <= 250 {
                            PeerId::channel_unchecked(id)
                        } else {
                            PeerId::user_unchecked(id)
                        };
                        tl::types::ChannelParticipantBanned {
                            left: true,
                            peer: peer.into(),
                            kicked_by: 1,
                            date: 1,
                            banned_rights: rights.clone(),
                            rank: None,
                        }
                        .into()
                    })
                    .collect(),
                chats: ids
                    .clone()
                    .filter(|id| (220..=250).contains(id))
                    .map(|id| {
                        tl::types::ChannelForbidden {
                            broadcast: true,
                            megagroup: false,
                            monoforum: false,
                            id,
                            access_hash: 1,
                            title: "channel".into(),
                            until_date: None,
                        }
                        .into()
                    })
                    .collect(),
                users: ids.filter(|&id| id > 251).map(user).collect(),
            }
            .into();
        Ok(answer.to_bytes())
    })
    .await;

    let mut participants =
        client.iter_participants(PeerId::channel_unchecked(CHAT).to_ambient_ref());
    let mut ids = Vec::new();
    while let Some(participant) = participants.next().await.unwrap() {
        assert!(matches!(participant.role, Role::Banned(_)));
        assert_eq!(
            participant.user().is_some(),
            participant.peer.id().kind() == PeerKind::User
        );
        ids.push(participant.peer.id());
    }
    let channels = (220..=250).map(PeerId::channel_unchecked);
    let users = (252..=COUNT).map(PeerId::user_unchecked);
    assert_eq!(ids, channels.chain(users).collect::<Vec<_>>());
}

fn dialog(peer: PeerId, pts: Option<i32>) -> tl::enums::Dialog {
    let mut settings = tl::types::PeerNotifySettings::CONSTRUCTOR_ID.to_bytes();
    settings.extend([0; 4]); // flags
    tl::types::Dialog {
        pinned: false,
        unread_mark: false,
        view_forum_as_messages: false,
        spam: false,
        peer: peer.into(),
        top_message: 1,
        read_inbox_max_id: 0,
        read_outbox_max_id: 0,
        unread_count: 0,
        unread_mentions_count: 0,
        unread_reactions_count: 0,
        unread_poll_votes_count: 0,
        notify_settings: tl::enums::PeerNotifySettings::from_bytes(&settings).unwrap(),
        pts,
        draft: None,
        folder_id: None,
        ttl_period: None,
    }
    .into()
}

fn dialogs(
    dialogs: Vec<tl::enums::Dialog>,
    messages: Vec<tl::enums::Message>,
    chats: Vec<tl::enums::Chat>,
    users: Vec<tl::enums::User>,
) -> test_server::Answer {
    let dialogs: tl::enums::messages::Dialogs = tl::types::messages::Dialogs {
        topics: None,
        dialogs,
        messages,
        chats,
        users,
    }
    .into();
    Ok(dialogs.to_bytes())
}

#[tokio::test]
async fn dialogs_without_information_of_the_peer_do_not_panic() {
    let unknown = PeerId::user_unchecked(1);
    let without_hash = PeerId::user_unchecked(2);
    let client = test_server::client(move |_, _| {
        dialogs(
            vec![dialog(unknown, None), dialog(without_hash, None)],
            vec![
                message(1, unknown, 1, "a"),
                message(1, without_hash, 1, "b"),
            ],
            vec![],
            vec![user(2)],
        )
    })
    .await;

    let mut dialogs = client.iter_dialogs();
    let dialog = dialogs.next().await.unwrap().unwrap();
    assert_eq!(dialog.peer_ref().id, without_hash);
    assert_eq!(dialog.last_message.unwrap().text(), "b");
    assert!(dialogs.next().await.unwrap().is_none());
}

#[tokio::test]
async fn dialogs_only_set_the_update_state_of_new_channels() {
    let client = test_server::client(|_, _| {
        dialogs(
            vec![
                dialog(PeerId::channel_unchecked(1), Some(20)),
                dialog(PeerId::channel_unchecked(2), Some(20)),
            ],
            vec![],
            vec![],
            vec![],
        )
    })
    .await;
    let session = &client.0.session;
    session
        .set_update_state(UpdateState::Channel { id: 1, pts: 10 })
        .await
        .unwrap();

    client.iter_dialogs().next().await.unwrap();

    let mut channels = session.updates_state().await.unwrap().channels;
    channels.sort_by_key(|channel| channel.id);
    assert_eq!(
        channels
            .iter()
            .map(|channel| (channel.id, channel.pts))
            .collect::<Vec<_>>(),
        [(1, 10), (2, 20)]
    );
}

#[tokio::test]
async fn check_password_does_not_reuse_parameters() {
    use tl::enums::PasswordKdfAlgo;

    let p = grammers_crypto::hex::from_hex(DH_PRIME);
    let prime = p.clone().try_into().unwrap();
    let password = move |srp_id: i64, g_b: Vec<u8>| tl::types::account::Password {
        has_recovery: false,
        has_secure_values: false,
        has_password: true,
        current_algo: Some(
            tl::types::PasswordKdfAlgoSha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow {
                salt1: vec![1],
                salt2: vec![2],
                p: p.clone(),
                g: 4, // always valid
            }
            .into(),
        ),
        srp_b: Some(g_b),
        srp_id: Some(srp_id),
        hint: None,
        email_unconfirmed_pattern: None,
        new_algo: PasswordKdfAlgo::Unknown,
        new_secure_algo: tl::enums::SecurePasswordKdfAlgo::Unknown,
        secure_random: vec![3; 256],
        pending_reset_date: None,
        login_email_pattern: None,
    };

    let proofs = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&proofs);
    let new_password = password.clone();
    let mut srp_id = 1;
    let client = test_server::client(move |_, request| {
        if let Ok(request) = tl::functions::auth::CheckPassword::from_boxed_bytes(request) {
            received.lock().unwrap().push(request.password);
            Err((400, "PASSWORD_HASH_INVALID"))
        } else {
            tl::functions::account::GetPassword::from_boxed_bytes(request).unwrap();
            srp_id += 1;
            let password: tl::enums::account::Password = new_password(srp_id, vec![5; 256]).into();
            Ok(password.to_bytes())
        }
    })
    .await;

    // The numbers are requested again if they aren't valid, instead of panicking.
    let token = PasswordToken::new(password(1, vec![5; 257]));
    let token = match client.check_password(token, "wrong").await {
        Err(SignInError::InvalidPassword(token)) => token,
        other => panic!("unexpected result: {other:?}"),
    };
    assert_eq!(token.password.srp_id, Some(3));

    let proofs = proofs.lock().unwrap();
    let [tl::enums::InputCheckPasswordSrp::Srp(proof)] = &proofs[..] else {
        panic!("unexpected proofs: {proofs:?}")
    };
    assert_eq!(proof.srp_id, 2);
    let chosen_by_server = modpow_u32(4, &[3; 256], &prime).unwrap();
    assert_ne!(proof.a, chosen_by_server);
}

#[tokio::test]
async fn check_password_with_an_unknown_algorithm_is_an_error() {
    let unknown = || tl::types::account::Password {
        has_recovery: false,
        has_secure_values: false,
        has_password: true,
        current_algo: Some(tl::enums::PasswordKdfAlgo::Unknown),
        srp_b: Some(vec![]),
        srp_id: Some(0),
        hint: None,
        email_unconfirmed_pattern: None,
        new_algo: tl::enums::PasswordKdfAlgo::Unknown,
        new_secure_algo: tl::enums::SecurePasswordKdfAlgo::Unknown,
        secure_random: vec![],
        pending_reset_date: None,
        login_email_pattern: None,
    };
    let client = test_server::client(move |_, _| {
        let password: tl::enums::account::Password = unknown().into();
        Ok(password.to_bytes())
    })
    .await;

    let result = client
        .check_password(PasswordToken::new(unknown()), "password")
        .await;
    assert!(matches!(
        result,
        Err(SignInError::Other(InvocationError::Dropped(_)))
    ));
}

#[tokio::test]
async fn login_code_that_requires_a_payment_is_an_error() {
    let client = test_server::client(|dc_id, _| {
        if dc_id != OTHER_DC {
            return Err((303, "PHONE_MIGRATE_4"));
        }
        let code: tl::enums::auth::SentCode = tl::types::auth::SentCodePaymentRequired {
            store_product: "".to_owned(),
            phone_code_hash: "".to_owned(),
            support_email_address: "".to_owned(),
            support_email_subject: "".to_owned(),
            premium_days: 7,
            currency: "".to_owned(),
            amount: 1,
        }
        .into();
        Ok(code.to_bytes())
    })
    .await;

    let result = client.request_login_code("+123", "").await;
    assert!(matches!(result, Err(InvocationError::Dropped(_))));
    assert_eq!(client.0.session.home_dc_id().unwrap(), OTHER_DC);
}

fn sent_code(r#type: tl::enums::auth::SentCodeType) -> tl::enums::auth::SentCode {
    tl::types::auth::SentCode {
        r#type,
        phone_code_hash: "hash".to_owned(),
        next_type: None,
        timeout: None,
    }
    .into()
}

#[tokio::test]
async fn codes_are_sent_back_as_they_were_received() {
    let email = tl::types::auth::SentCodeTypeEmailCode {
        apple_signin_allowed: false,
        google_signin_allowed: false,
        email_pattern: "a***@example.com".to_owned(),
        length: 6,
        reset_available_period: None,
        reset_pending_date: None,
    };
    let app = tl::types::auth::SentCodeTypeApp { length: 5 };

    for (r#type, phone_code, email_verification, error) in [
        (app.into(), Some("123"), None, "PHONE_CODE_INVALID"),
        (
            tl::enums::auth::SentCodeType::from(email),
            None,
            Some("123"),
            "CODE_INVALID",
        ),
    ] {
        let client = test_server::client(move |_, request| {
            if tl::functions::auth::SendCode::from_boxed_bytes(request).is_ok() {
                return Ok(sent_code(r#type.clone()).to_bytes());
            }
            let request = tl::functions::auth::SignIn::from_boxed_bytes(request).unwrap();
            assert_eq!(request.phone_number, "+123");
            assert_eq!(request.phone_code_hash, "hash");
            assert_eq!(request.phone_code.as_deref(), phone_code);
            assert_eq!(
                request.email_verification,
                email_verification
                    .map(|code: &str| tl::types::EmailVerificationCode {
                        code: code.to_owned()
                    })
                    .map(Into::into)
            );
            Err((400, error))
        })
        .await;

        let token = client.request_login_code("+123", "").await.unwrap();
        assert!(matches!(
            client.sign_in(&token, "123").await,
            Err(SignInError::InvalidCode)
        ));
    }
}

#[tokio::test]
async fn migration_without_datacenter_is_an_error() {
    let client = test_server::client(|_, _| Err((303, "USER_MIGRATE"))).await;

    let code = client.request_login_code("+123", "").await;
    assert!(code.is_err_and(|error| error.is("USER_MIGRATE")));
    let bot = client.bot_sign_in("", "").await;
    assert!(bot.is_err_and(|error| error.is("USER_MIGRATE")));
}

#[tokio::test]
async fn messages_missing_from_the_response_are_errors() {
    let client = test_server::client(|_, request| {
        if tl::functions::messages::ForwardMessages::from_boxed_bytes(request).is_ok() {
            Ok(tl::enums::Updates::TooLong.to_bytes())
        } else {
            messages_slice(vec![])
        }
    })
    .await;
    let peers = client.build_peer_map(vec![], vec![]).await;

    let message = message(1, PeerId::chat_unchecked(CHAT), 1, "");
    let message = Message::from_raw(&client, message, Some(chat()), peers.handle());
    let result = message.forward_to(chat()).await;
    assert!(matches!(result, Err(InvocationError::Dropped(_))));
    let result = message.reply_album(vec![]).await;
    assert!(matches!(result, Err(InvocationError::Dropped(_))));

    let update = tl::types::UpdateBotCallbackQuery {
        query_id: 1,
        user_id: 1,
        peer: PeerId::chat_unchecked(CHAT).into(),
        msg_id: 1,
        chat_instance: 1,
        data: None,
        game_short_name: None,
    };
    let state = State {
        date: 1,
        seq: 1,
        message_box: None,
    };
    let Update::CallbackQuery(query) = Update::from_raw(&client, update.into(), state, peers)
    else {
        panic!("unexpected update")
    };
    let result = query.load_message().await;
    assert!(matches!(result, Err(InvocationError::Dropped(_))));
}

#[tokio::test]
async fn updates_of_messages_without_peer_are_raw() {
    let client = test_server::client(|_, _| Err((500, "UNEXPECTED"))).await;
    let peers = client.build_peer_map(vec![], vec![]).await;
    let state = State {
        date: 1,
        seq: 1,
        message_box: None,
    };
    let update = tl::types::UpdateEditChannelMessage {
        message: tl::types::MessageEmpty {
            id: 1,
            peer_id: None,
        }
        .into(),
        pts: 1,
        pts_count: 1,
    };
    let update = Update::from_raw(&client, update.into(), state, peers);
    assert!(matches!(update, Update::Raw(_)));
}

#[tokio::test]
async fn unexpected_responses_are_errors() {
    let client = test_server::client(|_, request| {
        if tl::functions::messages::GetDialogs::from_boxed_bytes(request).is_ok() {
            let dialogs: tl::enums::messages::Dialogs =
                tl::types::messages::DialogsNotModified { count: 1 }.into();
            Ok(dialogs.to_bytes())
        } else if tl::functions::users::GetUsers::from_boxed_bytes(request).is_ok() {
            Ok(Vec::<tl::enums::User>::new().to_bytes())
        } else if tl::functions::channels::GetParticipants::from_boxed_bytes(request).is_ok() {
            Ok(tl::enums::channels::ChannelParticipants::NotModified.to_bytes())
        } else {
            let messages: tl::enums::messages::Messages =
                tl::types::messages::MessagesNotModified { count: 1 }.into();
            Ok(messages.to_bytes())
        }
    })
    .await;
    let channel = PeerId::channel_unchecked(CHAT).to_ambient_ref();

    fn is_dropped<T>(result: Result<T, InvocationError>) -> bool {
        matches!(result, Err(InvocationError::Dropped(_)))
    }
    assert!(is_dropped(client.iter_dialogs().next().await));
    assert!(is_dropped(client.get_me().await));
    assert!(is_dropped(client.iter_participants(channel).next().await));
    assert!(is_dropped(client.iter_messages(chat()).next().await));
    assert!(is_dropped(
        client.get_unread_mentions(chat(), None, 0, 1).await
    ));
}

#[tokio::test]
async fn resolve_peer_finds_yourself() {
    let client = test_server::client(|_, _| Ok(vec![user(SELF_ID)].to_bytes())).await;

    let peer = PeerId::self_user().to_ambient_ref();
    let peer = client.resolve_peer(peer).await.unwrap();
    assert_eq!(peer.id(), PeerId::user_unchecked(SELF_ID));
}

#[tokio::test]
async fn albums_keep_the_options_of_uploaded_media() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&sent);
    let client = test_server::client(move |_, request| {
        if let Ok(request) = tl::functions::messages::SendMultiMedia::from_boxed_bytes(request) {
            received.lock().unwrap().extend(request.multi_media);
            return Ok(tl::enums::Updates::TooLong.to_bytes());
        }
        let request = tl::functions::messages::UploadMedia::from_boxed_bytes(request).unwrap();
        let media: tl::enums::MessageMedia = match request.media {
            tl::enums::InputMedia::UploadedPhoto(_) => tl::types::MessageMediaPhoto {
                spoiler: false,
                live_photo: false,
                photo: Some(tl::types::PhotoEmpty { id: 1 }.into()),
                ttl_seconds: None,
                video: None,
            }
            .into(),
            _ => tl::types::MessageMediaDocument {
                nopremium: false,
                spoiler: false,
                video: false,
                round: false,
                voice: false,
                document: Some(tl::types::DocumentEmpty { id: 1 }.into()),
                alt_documents: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            }
            .into(),
        };
        Ok(media.to_bytes())
    })
    .await;

    let file = Uploaded::from_raw(
        tl::types::InputFile {
            id: 1,
            parts: 1,
            name: "file".to_owned(),
            md5_checksum: String::new(),
        }
        .into(),
    );
    let photo = tl::types::InputMediaUploadedPhoto {
        spoiler: true,
        live_photo: false,
        file: file.raw.clone(),
        stickers: None,
        ttl_seconds: None,
        video: None,
    };
    let video = InputVideo::new(file)
        .spoiler(true)
        .video_cover(Some(tl::enums::InputPhoto::Empty))
        .video_timestamp(Some(Duration::from_secs(3)));
    let album = vec![
        InputMedia::new().media(photo),
        InputMedia::new().media(video),
    ];
    client.send_album(chat(), album).await.unwrap();

    let sent = sent.lock().unwrap();
    let [
        tl::enums::InputSingleMedia::Media(photo),
        tl::enums::InputSingleMedia::Media(video),
    ] = &sent[..]
    else {
        panic!("unexpected album: {sent:?}")
    };
    let tl::enums::InputMedia::Photo(photo) = &photo.media else {
        panic!("not a photo")
    };
    assert!(photo.spoiler);
    let tl::enums::InputMedia::Document(video) = &video.media else {
        panic!("not a document")
    };
    assert!(video.spoiler);
    assert_eq!(video.video_cover, Some(tl::enums::InputPhoto::Empty));
    assert_eq!(video.video_timestamp, Some(3));
}

/// A photo that was already uploaded, and doesn't need to be uploaded again to send it.
fn photo() -> InputMedia {
    let mut media = InputMedia::new();
    media.media = Some(
        tl::types::InputMediaPhoto {
            spoiler: false,
            live_photo: false,
            id: tl::enums::InputPhoto::Empty,
            ttl_seconds: None,
            video: None,
        }
        .into(),
    );
    media
}

#[tokio::test]
async fn messages_and_albums_are_sent_as_replies() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&sent);
    let client = test_server::client(move |_, request| {
        let reply = if let Ok(r) = tl::functions::messages::SendMessage::from_boxed_bytes(request) {
            r.reply_to
        } else if let Ok(r) = tl::functions::messages::SendMedia::from_boxed_bytes(request) {
            r.reply_to
        } else {
            tl::functions::messages::SendMultiMedia::from_boxed_bytes(request)
                .unwrap()
                .reply_to
        };
        received.lock().unwrap().push(reply.unwrap());
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;

    let reply = ReplyTo::message(5).quote("the");
    let message = InputMessage::new().text("a").reply(reply.clone());
    client.send_message(chat(), message.clone()).await.unwrap();
    client
        .send_message(chat(), message.media(photo().media.unwrap()))
        .await
        .unwrap();
    for medias in [
        vec![photo().reply(reply.clone())],
        vec![photo().reply(reply.clone()), photo()],
    ] {
        client.send_album(chat(), medias).await.unwrap();
    }
    client
        .send_message(chat(), InputMessage::new().text("a").reply_to(Some(6)))
        .await
        .unwrap();

    let mut expected = vec![reply.to_raw(); 4];
    expected.push(ReplyTo::message(6).to_raw());
    assert_eq!(*sent.lock().unwrap(), expected);
}

/// Every option, with a value that isn't the one by default.
pub(super) fn all_options() -> SendOptions {
    SendOptions::new()
        .background(true)
        .clear_draft(true)
        .silent(true)
        .protected(true)
        .update_sticker_sets(true)
        .allow_paid_broadcast(true)
        .reply(7)
        .topic(5)
        .schedule_date(Some(UNIX_EPOCH + Duration::from_secs(1000)))
        .repeat(Duration::from_secs(86400))
        .send_as(chat())
        .effect(8)
        .paid_stars(9)
}

#[tokio::test]
async fn messages_are_sent_with_every_option() {
    let client = test_server::client(|_, request| {
        // All requests have the same options.
        macro_rules! check {
            ($request:ident) => {
                assert!($request.background && $request.clear_draft && $request.silent);
                assert!($request.noforwards && $request.update_stickersets_order);
                assert!($request.allow_paid_floodskip);
                assert_eq!($request.schedule_date, Some(1000));
                assert_eq!($request.send_as, Some(chat().into()));
                assert_eq!($request.effect, Some(8));
                assert_eq!($request.allow_paid_stars, Some(9));
                assert_eq!($request.reply_to, all_options().raw_reply_to(true));
            };
        }
        if let Ok(request) = tl::functions::messages::SendMessage::from_boxed_bytes(request) {
            check!(request);
            assert_eq!(request.schedule_repeat_period, Some(86400));
        } else if let Ok(request) = tl::functions::messages::SendMedia::from_boxed_bytes(request) {
            check!(request);
            assert_eq!(request.schedule_repeat_period, Some(86400));
            assert!(request.invert_media);
        } else {
            let request =
                tl::functions::messages::SendMultiMedia::from_boxed_bytes(request).unwrap();
            check!(request);
            assert!(request.invert_media);
        }
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;

    let message = InputMessage::new().text("a").options(all_options());
    client.send_message(chat(), message.clone()).await.unwrap();
    let message = message.invert_media(true).media(photo().media.unwrap());
    client.send_message(chat(), message).await.unwrap();
    // Those of the first media are only used if there's no other.
    let first = || photo().invert_media(true).reply_to(Some(100));
    for medias in [vec![first()], vec![first(), photo()]] {
        client
            .send_album_with_options(chat(), medias, all_options())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn messages_are_forwarded_with_every_option() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let request = tl::functions::messages::ForwardMessages::from_boxed_bytes(request).unwrap();
        received.lock().unwrap().push(request);
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;

    let options = ForwardOptions::new()
        .hide_captions(true)
        .with_my_score(true)
        .video_timestamp(Duration::from_secs(6))
        .options(all_options());
    for options in [
        options,
        ForwardOptions::new().hide_sender(true),
        ForwardOptions::new().options(SendOptions::new().topic(1)),
    ] {
        client
            .forward_messages_with_options(chat(), &[1, 2], chat(), options)
            .await
            .unwrap();
    }

    let mut requests = requests.lock().unwrap();
    for request in requests.iter_mut() {
        assert_eq!(request.random_id.len(), 2);
        request.random_id.clear();
    }
    let default = tl::functions::messages::ForwardMessages {
        silent: false,
        background: false,
        with_my_score: false,
        drop_author: false,
        drop_media_captions: false,
        noforwards: false,
        allow_paid_floodskip: false,
        from_ephemeral: false,
        from_peer: chat().into(),
        id: vec![1, 2],
        random_id: vec![],
        to_peer: chat().into(),
        top_msg_id: None,
        reply_to: None,
        schedule_date: None,
        schedule_repeat_period: None,
        send_as: None,
        quick_reply_shortcut: None,
        effect: None,
        video_timestamp: None,
        allow_paid_stars: None,
        suggested_post: None,
    };
    let every_option = tl::functions::messages::ForwardMessages {
        silent: true,
        background: true,
        with_my_score: true,
        // Captions can only be removed from copies.
        drop_author: true,
        drop_media_captions: true,
        noforwards: true,
        allow_paid_floodskip: true,
        top_msg_id: Some(5),
        schedule_date: Some(1000),
        schedule_repeat_period: Some(86400),
        send_as: Some(chat().into()),
        effect: Some(8),
        video_timestamp: Some(6),
        allow_paid_stars: Some(9),
        ..default.clone()
    };
    let copy = tl::functions::messages::ForwardMessages {
        drop_author: true,
        ..default.clone()
    };
    assert_eq!(*requests, [every_option, copy, default]);
}

#[tokio::test]
async fn messages_are_deleted_for_everyone_or_only_for_yourself() {
    let client = test_server::client(|_, request| {
        // How many are deleted says which request it was.
        let pts_count =
            if tl::functions::channels::DeleteMessages::from_boxed_bytes(request).is_ok() {
                3
            } else {
                let request =
                    tl::functions::messages::DeleteMessages::from_boxed_bytes(request).unwrap();
                assert_eq!(request.id, [1, 2]);
                if request.revoke { 2 } else { 1 }
            };
        let affected: tl::enums::messages::AffectedMessages =
            tl::types::messages::AffectedMessages { pts: 1, pts_count }.into();
        Ok(affected.to_bytes())
    })
    .await;
    let channel = PeerId::channel_unchecked(1).to_ambient_ref();

    let ids = &[1, 2];
    assert_eq!(client.delete_messages(channel, ids).await.unwrap(), 3);
    assert_eq!(client.delete_messages(chat(), ids).await.unwrap(), 2);
    assert_eq!(client.delete_messages_for_me(chat(), ids).await.unwrap(), 1);
    // They would be deleted for everyone.
    let result = client.delete_messages_for_me(channel, ids).await;
    assert!(matches!(result, Err(InvocationError::Dropped(_))));
}

#[tokio::test]
async fn messages_are_pinned_with_options() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let request =
            tl::functions::messages::UpdatePinnedMessage::from_boxed_bytes(request).unwrap();
        assert_eq!(request.id, 1);
        let mut requests = received.lock().unwrap();
        requests.push((request.silent, request.pm_oneside, request.unpin));
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;

    client.pin_message(chat(), 1).await.unwrap();
    for options in [
        PinOptions::new().notify(true),
        PinOptions::new().only_for_me(true),
    ] {
        client
            .pin_message_with_options(chat(), 1, options)
            .await
            .unwrap();
    }
    client.unpin_message(chat(), 1).await.unwrap();

    let expected = [
        (true, false, false),
        (false, false, false),
        (true, true, false),
        (true, false, true),
    ];
    assert_eq!(*requests.lock().unwrap(), expected);
}

#[tokio::test]
async fn bots_send_messages_to_topics_of_private_chats() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&sent);
    let client = test_server::client(move |_, request| {
        let request = tl::functions::messages::SendMessage::from_boxed_bytes(request).unwrap();
        let Some(tl::enums::InputReplyTo::Message(reply)) = request.reply_to else {
            panic!("no topic");
        };
        let mut sent = received.lock().unwrap();
        sent.push((reply.reply_to_msg_id, reply.top_msg_id));
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;
    let user = PeerId::user_unchecked(1).to_ambient_ref();
    let message = InputMessage::new().text("a").topic(5);

    client.send_message(user, message.clone()).await.unwrap();
    let bot = PeerInfo::User {
        id: SELF_ID,
        auth: None,
        bot: Some(true),
        is_self: Some(true),
    };
    client.0.session.cache_peer(bot).await.unwrap();
    client.send_message(user, message.clone()).await.unwrap();
    client.send_message(chat(), message).await.unwrap();

    assert_eq!(*sent.lock().unwrap(), [(5, None), (0, Some(5)), (5, None)]);
}

#[tokio::test]
async fn only_bots_that_allow_it_can_be_added_to_chats() {
    let client = test_server::client(|_, _| Err((500, "UNEXPECTED"))).await;
    for (is_bot, nochats, expected) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
    ] {
        let tl::enums::User::User(mut raw) = user(1) else {
            panic!("no user")
        };
        raw.bot = is_bot;
        raw.bot_nochats = nochats;
        let user = User::from_raw(&client, raw.into());
        assert_eq!(user.bot_supports_chats(), expected);
    }
}

#[tokio::test]
async fn messages_can_be_edited_to_be_rich() {
    let client = test_server::client(|_, request| {
        if let Ok(request) = tl::functions::messages::EditMessage::from_boxed_bytes(request) {
            assert!(request.rich_message.is_some());
            Ok(tl::enums::Updates::TooLong.to_bytes())
        } else {
            let request =
                tl::functions::messages::EditInlineBotMessage::from_boxed_bytes(request).unwrap();
            assert!(request.rich_message.is_some());
            Ok(true.to_bytes())
        }
    })
    .await;

    let message = || InputMessage::new().rich_message(InputRichMessage::markdown("# Title"));
    client.edit_message(chat(), 1, message()).await.unwrap();
    let id = tl::types::InputBotInlineMessageId {
        dc_id: HOME_DC,
        id: 1,
        access_hash: 1,
    };
    client
        .edit_inline_message(id.into(), message())
        .await
        .unwrap();
}

#[tokio::test]
async fn inline_results_end_with_an_empty_offset() {
    let client = test_server::client(|_, _| {
        let result = tl::types::BotInlineMediaResult {
            id: "1".to_owned(),
            r#type: "article".to_owned(),
            photo: None,
            document: None,
            title: None,
            description: None,
            send_message: tl::types::BotInlineMessageText {
                no_webpage: false,
                invert_media: false,
                message: "".to_owned(),
                entities: None,
                reply_markup: None,
            }
            .into(),
        };
        let results: tl::enums::messages::BotResults = tl::types::messages::BotResults {
            gallery: false,
            query_id: 1,
            next_offset: Some(String::new()),
            switch_pm: None,
            switch_webview: None,
            results: vec![result.into()],
            cache_time: 0,
            users: vec![],
        }
        .into();
        Ok(results.to_bytes())
    })
    .await;

    let mut results = client.inline_query(PeerId::user_unchecked(1).to_ambient_ref(), "");
    assert_eq!(results.next().await.unwrap().unwrap().id(), "1");
    assert!(results.next().await.unwrap().is_none());
}

#[tokio::test]
async fn very_long_bans_do_not_end_early() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::channels::EditBanned::from_boxed_bytes(request).unwrap();
        let tl::enums::ChatBannedRights::Rights(rights) = request.banned_rights;
        assert_eq!(rights.until_date, i32::MAX);
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;

    client
        .set_banned_rights(
            PeerId::channel_unchecked(CHAT).to_ambient_ref(),
            PeerId::user_unchecked(1).to_ambient_ref(),
        )
        .duration(Duration::from_secs(u64::from(u32::MAX)))
        .await
        .unwrap();
}
