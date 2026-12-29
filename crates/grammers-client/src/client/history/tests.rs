// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_session::types::PeerId;
use grammers_tl_types::functions::{channels, messages};
use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server::{self, raw};

const EMPTY_CHANNEL: i64 = 6;

fn channel(id: i64) -> PeerRef {
    PeerId::channel_unchecked(id).to_ambient_ref()
}

fn user() -> PeerRef {
    PeerId::user_unchecked(1).to_ambient_ref()
}

/// A client that answers what this needs, and what it did except for reading messages.
async fn client() -> (Client, Arc<Mutex<Vec<String>>>) {
    let done = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&done);
    let client = test_server::client(move |_, request| {
        let mut log = log.lock().unwrap();
        let affected = tl::types::messages::AffectedMessages {
            pts: 1,
            pts_count: 0,
        };
        let affected = tl::enums::messages::AffectedMessages::from(affected).to_bytes();
        if let Ok(request) = messages::GetHistory::from_boxed_bytes(request) {
            let is_empty = PeerRef::from(request.peer).id == channel(EMPTY_CHANNEL).id;
            let messages = if is_empty { 0..0 } else { 70..71 };
            let messages = tl::types::messages::Messages {
                messages: messages
                    .map(|id| raw::message(id, channel(5).id).into())
                    .collect(),
                topics: Vec::new(),
                chats: vec![raw::channel(5)],
                users: Vec::new(),
            };
            Ok(tl::enums::messages::Messages::from(messages).to_bytes())
        } else if let Ok(request) = messages::DeleteHistory::from_boxed_bytes(request) {
            let (clear, everyone) = (request.just_clear, request.revoke);
            log.push(format!("delete {} {clear} {everyone}", request.max_id));
            let affected = tl::types::messages::AffectedHistory {
                pts: 1,
                pts_count: 0,
                offset: 0,
            };
            Ok(tl::enums::messages::AffectedHistory::from(affected).to_bytes())
        } else if let Ok(request) = channels::DeleteHistory::from_boxed_bytes(request) {
            let everyone = request.for_everyone;
            log.push(format!("delete channel {} {everyone}", request.max_id));
            Ok(tl::enums::Updates::TooLong.to_bytes())
        } else if let Ok(request) = messages::ReadHistory::from_boxed_bytes(request) {
            log.push(format!("read {}", request.max_id));
            Ok(affected)
        } else if let Ok(request) = channels::ReadHistory::from_boxed_bytes(request) {
            log.push(format!("read channel {}", request.max_id));
            Ok(true.to_bytes())
        } else if let Ok(request) = messages::ReadDiscussion::from_boxed_bytes(request) {
            log.push(format!(
                "read {} in {}",
                request.read_max_id, request.msg_id
            ));
            Ok(true.to_bytes())
        } else if let Ok(request) = messages::ReadMessageContents::from_boxed_bytes(request) {
            log.push(format!("contents {:?}", request.id));
            Ok(affected)
        } else if let Ok(request) = channels::ReadMessageContents::from_boxed_bytes(request) {
            log.push(format!("contents of channel {:?}", request.id));
            Ok(true.to_bytes())
        } else {
            let request = messages::GetMessagesViews::from_boxed_bytes(request).unwrap();
            log.push(format!("views {} {}", request.id.len(), request.increment));
            let views = tl::types::messages::MessageViews {
                views: request
                    .id
                    .iter()
                    .filter(|&&id| id != 0)
                    .map(|id| {
                        tl::types::MessageViews {
                            views: Some(id * 2),
                            forwards: None,
                            replies: None,
                        }
                        .into()
                    })
                    .collect(),
                chats: Vec::new(),
                users: Vec::new(),
            };
            Ok(tl::enums::messages::MessageViews::from(views).to_bytes())
        }
    })
    .await;
    (client, done)
}

fn take(done: &Mutex<Vec<String>>) -> Vec<String> {
    std::mem::take(&mut *done.lock().unwrap())
}

#[tokio::test]
async fn histories_are_deleted() {
    let (client, done) = client().await;
    let user = user();
    client.delete_history(user, true).await.unwrap();
    client.clear_history(user, false).await.unwrap();
    assert_eq!(take(&done), ["delete 0 false true", "delete 0 true false"]);

    let large = channel(5);
    client.delete_history(large, true).await.unwrap();
    client.clear_history(large, false).await.unwrap();
    assert_eq!(
        take(&done),
        ["delete channel 70 true", "delete channel 70 false"]
    );

    let empty = channel(EMPTY_CHANNEL);
    client.delete_history(empty, true).await.unwrap();
    assert!(take(&done).is_empty());
}

#[tokio::test]
async fn messages_are_read() {
    let (client, done) = client().await;
    let (user, channel) = (user(), channel(5));

    client.mark_as_read_until(user, 7).await.unwrap();
    client.mark_as_read_until(channel, 7).await.unwrap();
    client.mark_as_read(user).await.unwrap();
    client.mark_as_read(channel).await.unwrap();
    client.mark_thread_as_read(channel, 3, 8).await.unwrap();
    assert_eq!(
        take(&done),
        [
            "read 7",
            "read channel 7",
            "read 0",
            "read channel 0",
            "read 8 in 3"
        ]
    );

    let ids = [4, 5];
    client.mark_contents_as_read(user, &ids).await.unwrap();
    client.mark_contents_as_read(channel, &ids).await.unwrap();
    client.mark_contents_as_read(user, &[]).await.unwrap();
    assert_eq!(
        take(&done),
        ["contents [4, 5]", "contents of channel [4, 5]"]
    );
}

#[tokio::test]
async fn views_are_counted() {
    let (client, done) = client().await;
    let channel = channel(5);
    let ids: Vec<i32> = (1..=150).collect();
    let views = client.view_messages(channel, &ids).await.unwrap();
    assert_eq!(views.len(), 150);
    for (views, id) in views.iter().zip(ids) {
        assert_eq!((views.message_id, views.views), (id, Some(id * 2)));
    }
    client.message_views(channel, &[1]).await.unwrap();
    assert_eq!(
        take(&done),
        ["views 100 true", "views 50 true", "views 1 false"]
    );

    // It's unknown which message each one is from.
    assert!(client.view_messages(channel, &[0, 1]).await.is_err());
}
