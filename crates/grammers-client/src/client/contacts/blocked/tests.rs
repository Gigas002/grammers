// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server;
use crate::test_server::raw::{channel, user};

fn blocked(id: PeerId, date: i32) -> tl::enums::PeerBlocked {
    let peer_id = id.into();
    tl::types::PeerBlocked { peer_id, date }.into()
}

#[tokio::test]
async fn every_page_is_fetched() {
    let client = test_server::client(|_, request| {
        let request = tl::functions::contacts::GetBlocked::from_boxed_bytes(request).unwrap();
        assert!(!request.my_stories_from);
        // Fewer than asked for don't mean that there are no more.
        let ids: Vec<_> = (1..=250)
            .skip(request.offset as usize)
            .take(request.limit.min(90) as usize)
            .collect();
        let page = tl::types::contacts::BlockedSlice {
            count: 250,
            blocked: ids
                .iter()
                .map(|&id| blocked(PeerId::user_unchecked(id), 1000 - id as i32))
                .collect(),
            chats: Vec::new(),
            // One of them has no information.
            users: ids.into_iter().filter(|&id| id != 5).map(user).collect(),
        };
        Ok(tl::enums::contacts::Blocked::from(page).to_bytes())
    })
    .await;

    let mut iter = client.iter_blocked(BlockList::Main);
    assert_eq!(iter.total().await.unwrap(), 250);
    let mut found = Vec::new();
    while let Some(blocked) = iter.next().await.unwrap() {
        found.push((blocked.peer.id(), blocked.date));
    }
    let expected: Vec<_> = (1..=250)
        .filter(|&id| id != 5)
        .map(|id| (PeerId::user_unchecked(id), 1000 - id as i32))
        .collect();
    assert_eq!(found, expected);

    let mut iter = client.iter_blocked(BlockList::Main).limit(3);
    let mut count = 0;
    while iter.next().await.unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, 3);
}

#[tokio::test]
async fn a_complete_list_is_only_fetched_once() {
    let mut requests = 0;
    let client = test_server::client(move |_, request| {
        let request = tl::functions::contacts::GetBlocked::from_boxed_bytes(request).unwrap();
        assert!(request.my_stories_from);
        requests += 1;
        assert_eq!(requests, 1);
        let all = tl::types::contacts::Blocked {
            blocked: vec![blocked(PeerId::channel_unchecked(1), 5)],
            chats: vec![channel(1)],
            users: Vec::new(),
        };
        Ok(tl::enums::contacts::Blocked::from(all).to_bytes())
    })
    .await;

    let mut iter = client.iter_blocked(BlockList::Stories);
    let first = iter.next().await.unwrap().unwrap();
    assert_eq!(first.peer.id(), PeerId::channel_unchecked(1));
    assert!(iter.next().await.unwrap().is_none());
    assert_eq!(iter.total().await.unwrap(), 1);
}

#[tokio::test]
async fn peers_are_blocked_in_each_list() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let mut requests = received.lock().unwrap();
        if let Ok(request) = tl::functions::contacts::Block::from_boxed_bytes(request) {
            requests.push(("block", request.my_stories_from));
        } else if let Ok(request) = tl::functions::contacts::Unblock::from_boxed_bytes(request) {
            requests.push(("unblock", request.my_stories_from));
        } else {
            let request =
                tl::functions::contacts::BlockFromReplies::from_boxed_bytes(request).unwrap();
            assert_eq!(request.msg_id, 7);
            assert!(request.delete_message && !request.delete_history && request.report_spam);
            return Ok(tl::enums::Updates::TooLong.to_bytes());
        }
        Ok(true.to_bytes())
    })
    .await;

    let peer = PeerId::user_unchecked(1).to_ambient_ref();
    client.block(peer, BlockList::Main).await.unwrap();
    client.block(peer, BlockList::Stories).await.unwrap();
    client.unblock(peer, BlockList::Main).await.unwrap();
    client.unblock(peer, BlockList::Stories).await.unwrap();
    let expected = [
        ("block", false),
        ("block", true),
        ("unblock", false),
        ("unblock", true),
    ];
    assert_eq!(*requests.lock().unwrap(), expected);

    let options = BlockFromReplies::new()
        .delete_message(true)
        .report_spam(true);
    client.block_from_replies(7, options).await.unwrap();
}
