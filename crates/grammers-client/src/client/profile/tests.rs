// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerId;
use grammers_tl_types::{self as tl, Deserializable, Identifiable, Serializable};

use crate::test_server::raw::{channel, from_fields, group, no_flags, notify_settings, text, user};
use crate::test_server::{self, Answer, SELF_ID};

fn full_user(id: i64) -> tl::types::UserFull {
    let mut settings = tl::types::PeerSettings::CONSTRUCTOR_ID.to_bytes();
    settings.extend(no_flags());
    let tl::enums::UserFull::Full(user) = from_fields::<tl::types::UserFull, _>(&[
        no_flags(),
        no_flags(),
        id.to_bytes(),
        settings,
        notify_settings(),
        3i32.to_bytes(), // common chats
    ]);
    user
}

fn answer_user(full_user: tl::types::UserFull, users: Vec<tl::enums::User>) -> Answer {
    let full: tl::enums::users::UserFull = tl::types::users::UserFull {
        full_user: full_user.into(),
        chats: vec![channel(5)],
        users,
    }
    .into();
    Ok(full.to_bytes())
}

fn answer_chat(full_chat: tl::enums::ChatFull, chats: Vec<tl::enums::Chat>) -> Answer {
    let full: tl::enums::messages::ChatFull = tl::types::messages::ChatFull {
        full_chat,
        chats,
        users: vec![user(1), user(2)],
    }
    .into();
    Ok(full.to_bytes())
}

#[tokio::test]
async fn users_have_their_full_information() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::users::GetFullUser::from_boxed_bytes(request).unwrap();
        let tl::enums::InputUser::User(id) = request.id else {
            panic!("unexpected user: {:?}", request.id)
        };
        let mut full = full_user(id.user_id);
        full.about = Some("hello".to_owned());
        full.personal_channel_id = Some(5);
        full.personal_channel_message = Some(6);
        answer_user(full, vec![user(1)])
    })
    .await;

    let user = PeerId::user_unchecked(1);
    let full = client.full_user(user.to_ambient_ref()).await.unwrap();
    assert_eq!(full.user().id(), user);
    assert_eq!(full.bio(), Some("hello"));
    assert_eq!(full.common_chats_count(), 3);
    let (channel, message) = full.personal_channel().unwrap();
    assert_eq!(message, Some(6));
    assert_eq!(full.mentioned_peer(channel).unwrap().id(), channel);

    // Who isn't in the answer, and who isn't a user.
    let other = PeerId::user_unchecked(3).to_ambient_ref();
    assert!(client.full_user(other).await.is_err());
    assert!(client.full_user(channel.to_ambient_ref()).await.is_err());
}

#[tokio::test]
async fn chats_have_their_full_information() {
    let client = test_server::client(|_, request| {
        if tl::functions::messages::GetFullChat::from_boxed_bytes(request).is_ok() {
            let members = [1, 2, 3]
                .map(|user_id| {
                    tl::types::ChatParticipant {
                        user_id,
                        inviter_id: 1,
                        date: 0,
                        rank: None,
                    }
                    .into()
                })
                .to_vec();
            let participants = tl::types::ChatParticipants {
                chat_id: 7,
                participants: members,
                version: 0,
            };
            let full = from_fields::<tl::types::ChatFull, _>(&[
                no_flags(),
                7i64.to_bytes(),
                text("about a group"),
                tl::enums::ChatParticipants::from(participants).to_bytes(),
                notify_settings(),
            ]);
            answer_chat(full, vec![group(7)])
        } else {
            tl::functions::channels::GetFullChannel::from_boxed_bytes(request).unwrap();
            let zeros = 0i32.to_bytes();
            let mut bots = Vec::<tl::enums::BotInfo>::new().to_bytes();
            bots.extend(&zeros); // pts
            let photo = tl::enums::Photo::from(tl::types::PhotoEmpty { id: 0 });
            let full = from_fields::<tl::types::ChannelFull, _>(&[
                no_flags(),
                no_flags(),
                5i64.to_bytes(),
                text("about a channel"),
                zeros.repeat(3),
                photo.to_bytes(),
                notify_settings(),
                bots,
            ]);
            answer_chat(full, vec![channel(5), group(7)])
        }
    })
    .await;

    let id = PeerId::chat_unchecked(7);
    let full = client.full_chat(id.to_ambient_ref()).await.unwrap();
    assert_eq!(full.peer().id(), id);
    assert_eq!(full.description(), "about a group");
    assert_eq!(full.members_count(), Some(3));
    // One of them isn't in the answer.
    let members = full.members();
    let members: Vec<_> = members.iter().map(|member| member.peer.id()).collect();
    assert_eq!(members, [1, 2].map(PeerId::user_unchecked));

    let id = PeerId::channel_unchecked(5);
    let full = client.full_chat(id.to_ambient_ref()).await.unwrap();
    assert_eq!(full.peer().id(), id);
    assert_eq!(full.description(), "about a channel");
    assert_eq!(full.members_count(), None);
    assert!(full.members().is_empty());
    assert!(full.photo().is_none());

    let user = PeerId::user_unchecked(1).to_ambient_ref();
    assert!(client.full_chat(user).await.is_err());
}

#[tokio::test]
async fn your_profile_can_be_changed() {
    let client = test_server::client(|_, request| {
        if let Ok(request) = tl::functions::account::UpdateProfile::from_boxed_bytes(request) {
            let name = (request.first_name, request.last_name, request.about);
            let expected = [
                (Some("A".to_owned()), Some(String::new()), None),
                (None, None, Some("bio".to_owned())),
            ];
            assert!(expected.contains(&name), "{name:?}");
            Ok(user(SELF_ID).to_bytes())
        } else if let Ok(request) =
            tl::functions::account::UpdateUsername::from_boxed_bytes(request)
        {
            match request.username.as_str() {
                "new" => Ok(user(SELF_ID).to_bytes()),
                "same" => Err((400, "USERNAME_NOT_MODIFIED")),
                _ => Err((400, "USERNAME_OCCUPIED")),
            }
        } else {
            tl::functions::users::GetUsers::from_boxed_bytes(request).unwrap();
            Ok(vec![user(SELF_ID)].to_bytes())
        }
    })
    .await;

    let me = PeerId::user_unchecked(SELF_ID);
    assert_eq!(client.set_name("A", "").await.unwrap().id(), me);
    assert_eq!(client.set_bio("bio").await.unwrap().id(), me);
    assert_eq!(client.set_username("new").await.unwrap().id(), me);
    assert_eq!(client.set_username("same").await.unwrap().id(), me);
    let error = client.set_username("taken").await.unwrap_err();
    assert!(matches!(error, InvocationError::Rpc(error) if error.name == "USERNAME_OCCUPIED"));
}
