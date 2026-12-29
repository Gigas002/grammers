// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_session::types::PeerId;
use grammers_tl_types::functions::{account, feed, messages};
use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server::{self, Answer, raw};

const VIDEO: i32 = 3;

fn message(random_id: &[u8]) -> tl::types::SponsoredMessage {
    tl::types::SponsoredMessage {
        recommended: false,
        can_report: true,
        random_id: random_id.to_vec(),
        url: "https://t.me/name".to_owned(),
        title: "Title".to_owned(),
        message: "Text".to_owned(),
        entities: None,
        photo: Some(raw::photo(1)),
        media: None,
        color: None,
        button_text: "Open".to_owned(),
        sponsor_info: Some("Sponsor".to_owned()),
        additional_info: None,
        min_display_duration: Some(5),
        max_display_duration: Some(3),
    }
}

fn found(random_id: &[u8], posts_between: Option<i32>, start_delay: Option<i32>) -> Answer {
    let found = tl::types::messages::SponsoredMessages {
        posts_between,
        start_delay,
        between_delay: None,
        first_after_posts: None,
        messages: vec![message(random_id).into()],
        chats: vec![raw::channel(5)],
        users: Vec::new(),
    };
    Ok(tl::enums::messages::SponsoredMessages::from(found).to_bytes())
}

/// Reports are answered with an option at first, and then as the option says.
fn report(option: &[u8]) -> Answer {
    use tl::enums::channels::SponsoredMessageReportResult as Report;
    let report = match option {
        b"" => {
            let options = ["reported", "hidden", "premium", "expired", "other"].map(|text| {
                tl::types::SponsoredMessageReportOption {
                    text: text.to_uppercase(),
                    option: text.as_bytes().to_vec(),
                }
                .into()
            });
            tl::types::channels::SponsoredMessageReportResultChooseOption {
                title: "Why?".to_owned(),
                options: options.to_vec(),
            }
            .into()
        }
        b"reported" => Report::Reported,
        b"hidden" => Report::AdsHidden,
        b"premium" => return Err((400, "PREMIUM_ACCOUNT_REQUIRED")),
        b"expired" => return Err((400, "AD_EXPIRED")),
        _ => return Err((400, "OPTION_INVALID")),
    };
    Ok(report.to_bytes())
}

/// The client, and what was sent except for asking for the messages and reporting them.
async fn client() -> (Client, Arc<Mutex<Vec<String>>>) {
    let done = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&done);
    let client = test_server::client(move |_, request| {
        let mut log = log.lock().unwrap();
        if let Ok(request) = messages::GetSponsoredMessages::from_boxed_bytes(request) {
            let chat = PeerRef::from(request.peer).id;
            if chat != PeerId::channel_unchecked(5) {
                return Ok(tl::enums::messages::SponsoredMessages::Empty.to_bytes());
            }
            return match request.msg_id {
                Some(VIDEO) => found(b"video", None, Some(10)),
                _ => found(b"chat", Some(20), None),
            };
        } else if let Ok(request) = feed::GetSponsoredMessages::from_boxed_bytes(request) {
            assert!(request.for_you);
            return found(b"feed", Some(-1), None);
        } else if let Ok(request) = messages::ReportSponsoredMessage::from_boxed_bytes(request) {
            assert_eq!(request.random_id, b"chat");
            return report(&request.option);
        }
        if let Ok(request) = messages::ViewSponsoredMessage::from_boxed_bytes(request) {
            let id = String::from_utf8(request.random_id).unwrap();
            log.push(format!("view {id}"));
        } else if let Ok(request) = messages::ClickSponsoredMessage::from_boxed_bytes(request) {
            let (media, fullscreen) = (request.media, request.fullscreen);
            log.push(format!("click {media} {fullscreen}"));
        } else {
            let request = account::ToggleSponsoredMessages::from_boxed_bytes(request).unwrap();
            log.push(format!("show {}", request.enabled));
        }
        Ok(true.to_bytes())
    })
    .await;
    (client, done)
}

#[tokio::test]
async fn sponsored_messages_are_found_everywhere() {
    let (client, _) = client().await;
    let channel = PeerId::channel_unchecked(5);
    let in_chat = client.sponsored_messages(channel.to_ambient_ref());
    let in_chat = in_chat.await.unwrap();
    assert_eq!(in_chat.posts_between, Some(20));
    let message = &in_chat.messages[0];
    assert_eq!((message.title(), message.text()), ("Title", "Text"));
    assert_eq!(message.url(), "https://t.me/name");
    assert_eq!(message.sponsor_info(), Some("Sponsor"));
    assert!(message.photo().is_some() && message.media().is_none());
    assert!(message.peers().get(channel).is_some());

    let in_video = client.sponsored_messages_in_video(channel.to_ambient_ref(), VIDEO);
    let in_video = in_video.await.unwrap();
    assert_eq!(in_video.start_delay, Some(Duration::from_secs(10)));
    let duration = in_video.messages[0].display_duration();
    assert_eq!(duration, Some((seconds(5), seconds(5))));

    let in_feed = client.sponsored_messages_in_feed(true).await.unwrap();
    assert_eq!(in_feed.messages[0].raw.random_id, b"feed");
    assert_eq!(in_feed.posts_between, None);

    let bot = PeerId::user_unchecked(1).to_ambient_ref();
    let nothing = client.sponsored_messages(bot).await.unwrap();
    assert!(nothing.messages.is_empty() && nothing.posts_between.is_none());
}

#[tokio::test]
async fn sponsored_messages_are_seen_and_clicked() {
    let (client, done) = client().await;
    let channel = PeerId::channel_unchecked(5).to_ambient_ref();
    let found = client.sponsored_messages(channel).await.unwrap();
    let message = &found.messages[0];
    client.view_sponsored_message(message).await.unwrap();
    for click in [
        SponsoredClick::Link,
        SponsoredClick::Media,
        SponsoredClick::Fullscreen,
    ] {
        client
            .click_sponsored_message(message, click)
            .await
            .unwrap();
    }
    client.show_sponsored_messages(false).await.unwrap();
    assert_eq!(
        *done.lock().unwrap(),
        [
            "view chat",
            "click false false",
            "click true false",
            "click false true",
            "show false"
        ]
    );
}

#[tokio::test]
async fn sponsored_messages_are_reported() {
    let (client, _) = client().await;
    let channel = PeerId::channel_unchecked(5).to_ambient_ref();
    let found = client.sponsored_messages(channel).await.unwrap();
    let message = &found.messages[0];
    let report = client.report_sponsored_message(message, None).await;
    let SponsoredReport::ChooseOption { title, options } = report.unwrap() else {
        panic!("an option has to be chosen");
    };
    assert_eq!((&*title, &*options[0].text), ("Why?", "REPORTED"));

    let expected = [
        Some(SponsoredReport::Reported),
        Some(SponsoredReport::AdsHidden),
        Some(SponsoredReport::PremiumRequired),
        Some(SponsoredReport::Expired),
        None,
    ];
    assert_eq!(options.len(), expected.len());
    for (option, expected) in options.iter().zip(expected) {
        let report = client.report_sponsored_message(message, Some(option)).await;
        assert_eq!(report.ok(), expected);
    }
}
