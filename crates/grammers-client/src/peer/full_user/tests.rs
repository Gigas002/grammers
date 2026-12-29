// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types::{self as tl, Identifiable, Serializable};

use super::*;
use crate::test_server;
use crate::test_server::raw::{from_fields, no_flags, notify_settings, photo, user};

async fn full(change: impl FnOnce(&mut tl::types::UserFull)) -> FullUser {
    let client = test_server::client(|_, _| unreachable!()).await;
    let peers = client.build_peer_map(vec![user(1)], Vec::new()).await;
    let mut settings = tl::types::PeerSettings::CONSTRUCTOR_ID.to_bytes();
    settings.extend(no_flags());
    let tl::enums::UserFull::Full(mut raw) = from_fields::<tl::types::UserFull, _>(&[
        no_flags(),
        no_flags(),
        1i64.to_bytes(),
        settings,
        notify_settings(),
        0i32.to_bytes(),
    ]);
    change(&mut raw);
    FullUser::new(raw, peers).unwrap()
}

#[tokio::test]
async fn what_is_missing_is_empty() {
    let user = full(|_| {}).await;
    assert_eq!(user.bio(), None);
    assert_eq!(user.birthday(), None);
    assert!(user.photo().is_none());
    assert_eq!(user.note(), None);
    assert_eq!(user.personal_channel(), None);
    assert!(!user.is_archived() && !user.is_blocked() && !user.can_be_called());
    assert_eq!(user.bot_description(), None);
    assert!(user.bot_commands().is_empty());
}

#[tokio::test]
async fn the_photo_is_the_one_that_is_shown() {
    let id = |user: &FullUser| user.photo().map(|photo| photo.id());

    let user = full(|raw| raw.fallback_photo = Some(photo(3))).await;
    assert_eq!(id(&user), Some(3));
    let user = full(|raw| {
        raw.fallback_photo = Some(photo(3));
        raw.profile_photo = Some(photo(2));
    })
    .await;
    assert_eq!(id(&user), Some(2));
    let user = full(|raw| {
        raw.profile_photo = Some(photo(2));
        raw.personal_photo = Some(photo(1));
    })
    .await;
    assert_eq!(id(&user), Some(1));
    // One without contents is as if it wasn't there.
    let user = full(|raw| {
        raw.profile_photo = Some(photo(2));
        raw.personal_photo = Some(tl::types::PhotoEmpty { id: 1 }.into());
    })
    .await;
    assert_eq!(id(&user), Some(2));
}

#[tokio::test]
async fn everything_in_the_profile_can_be_read() {
    let user = full(|raw| {
        raw.birthday = Some(
            tl::types::Birthday {
                day: 29,
                month: 2,
                year: None,
            }
            .into(),
        );
        raw.folder_id = Some(1);
        raw.phone_calls_available = true;
        raw.bot_info = Some(
            tl::types::BotInfo {
                has_preview_medias: false,
                user_id: Some(1),
                description: Some("a bot".to_owned()),
                description_photo: None,
                description_document: None,
                commands: Some(vec![
                    tl::types::BotCommand {
                        ephemeral: false,
                        command: "start".to_owned(),
                        description: "Starts".to_owned(),
                    }
                    .into(),
                ]),
                menu_button: None,
                privacy_policy_url: None,
                app_settings: None,
                verifier_settings: None,
            }
            .into(),
        );
    })
    .await;
    let birthday = user.birthday().unwrap();
    assert_eq!((birthday.day, birthday.month, birthday.year), (29, 2, None));
    assert!(user.is_archived() && user.can_be_called());
    assert_eq!(user.bot_description(), Some("a bot"));
    assert_eq!(user.bot_commands(), [("start", "Starts")]);
}
