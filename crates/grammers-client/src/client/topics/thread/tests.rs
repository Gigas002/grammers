// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;
use grammers_tl_types::{self as tl, Deserializable};

use super::*;
use crate::test_server::{self, message, messages_slice};

/// Answers with the messages of a thread as Telegram does. Their identifiers are the multiples of 3
/// up to 900, because the others aren't in the thread.
async fn client(posted_in: PeerId) -> Client {
    test_server::client(move |_, request| {
        let request = tl::functions::messages::GetReplies::from_boxed_bytes(request).unwrap();
        assert_eq!(request.msg_id, 2);
        let ids: Vec<i32> = (1..=300).rev().map(|id| id * 3).collect();
        let offset = match request.offset_id {
            0 => 0,
            offset_id => ids.iter().filter(|&&id| id >= offset_id).count() as i32,
        };
        let start = (offset + request.add_offset).max(0);
        let end = (offset + request.add_offset + request.limit).max(0);
        messages_slice(
            ids.into_iter()
                .take(end as usize)
                .skip(start as usize)
                .filter(|&id| id > request.min_id)
                .map(|id| message(id, posted_in, id, "in a thread"))
                .collect(),
        )
    })
    .await
}

#[tokio::test]
async fn threads_are_read_in_both_orders() {
    let forum = PeerId::channel_unchecked(1);
    let client = client(forum).await;
    let newest_first: Vec<_> = (1..=300).rev().map(|id| id * 3).collect();
    for reverse in [false, true] {
        let mut iter = client
            .iter_thread(forum.to_ambient_ref(), 2)
            .reverse(reverse);
        let mut ids = Vec::new();
        while let Some(message) = iter.next().await.unwrap() {
            ids.push(message.id());
        }
        if reverse {
            ids.reverse();
        }
        assert_eq!(ids, newest_first);
    }

    let mut iter = client.iter_thread(forum.to_ambient_ref(), 2);
    let first = iter.next().await.unwrap().unwrap();
    // The chat is the one that was asked for, so it doesn't have to be found.
    let chat = first.peer_ref().await.unwrap();
    assert_eq!(chat, Some(forum.to_ambient_ref()));
}

#[tokio::test]
async fn comments_are_in_the_group_and_not_in_the_channel() {
    let group = PeerId::channel_unchecked(8);
    let client = client(group).await;
    let channel = PeerId::channel_unchecked(1).to_ambient_ref();

    let mut iter = client.iter_thread(channel, 2).offset_id(10).limit(2);
    let mut found = 0;
    while let Some(message) = iter.next().await.unwrap() {
        found += 1;
        assert!(message.id() < 10);
        assert_eq!(message.peer_id(), group);
        // Nothing is known about the group, but it isn't the channel.
        assert_eq!(message.peer_ref().await.unwrap(), None);
    }
    assert_eq!(found, 2);
}
