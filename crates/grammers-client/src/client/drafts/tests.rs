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
use crate::message::{ReplyTo, SendOptions};
use crate::test_server;
use crate::test_server::raw::user;

/// The draft that Telegram shows after saving it.
fn saved(request: tl::functions::messages::SaveDraft) -> tl::enums::DraftMessage {
    tl::types::DraftMessage {
        no_webpage: request.no_webpage,
        invert_media: request.invert_media,
        reply_to: request.reply_to,
        message: request.message,
        entities: request.entities,
        media: request.media,
        date: 1000,
        effect: request.effect,
        suggested_post: None,
        rich_message: None,
        ai_style: None,
    }
    .into()
}

#[tokio::test]
async fn saved_drafts_can_be_saved_again_without_changes() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let mut requests = received.lock().unwrap();
        if let Ok(request) = tl::functions::messages::SaveDraft::from_boxed_bytes(request) {
            requests.push(request);
            return Ok(true.to_bytes());
        }
        tl::functions::messages::GetAllDrafts::from_boxed_bytes(request).unwrap();
        let removed = tl::types::DraftMessageEmpty {
            date: None,
            ai_style: None,
        };
        let updates = [
            (1, saved(requests.last().unwrap().clone())),
            (2, removed.into()),
        ]
        .map(|(user_id, draft)| {
            tl::types::UpdateDraftMessage {
                peer: tl::types::PeerUser { user_id }.into(),
                top_msg_id: Some(5),
                saved_peer_id: None,
                draft,
            }
            .into()
        });
        let all: tl::enums::Updates = tl::types::Updates {
            updates: updates.to_vec(),
            users: vec![user(1), user(2)],
            chats: Vec::new(),
            date: 0,
            seq: 0,
        }
        .into();
        Ok(all.to_bytes())
    })
    .await;

    let peer = PeerId::user_unchecked(1).to_ambient_ref();
    let bold = tl::types::MessageEntityBold {
        offset: 0,
        length: 5,
    };
    let reply = ReplyTo::message(7).quote("quote");
    let message = InputMessage::new()
        .text("draft")
        .fmt_entities([bold.into()])
        .invert_media(true)
        .options(SendOptions::new().reply(reply).topic(5).effect(8));
    client.save_draft(peer, message).await.unwrap();

    let drafts = client.drafts().await.unwrap();
    let [draft] = drafts.as_slice() else {
        panic!("removed drafts shouldn't be here: {drafts:?}")
    };
    assert_eq!(draft.peer_id, peer.id);
    assert_eq!(draft.peer.as_ref().unwrap().id(), peer.id);
    assert_eq!(draft.topic, Some(5));
    assert_eq!(draft.draft.text(), "draft");
    client.save_draft(peer, draft.to_input()).await.unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests[0].message, "draft");
    assert_eq!(requests[0].effect, Some(8));
    assert!(requests[0].no_webpage && requests[0].invert_media);
    assert_eq!(requests[0], requests[1]);
}

#[tokio::test]
async fn drafts_are_removed_from_the_chat_or_the_topic() {
    let mut requests = 0;
    let client = test_server::client(move |_, request| {
        requests += 1;
        if requests == 3 {
            tl::functions::messages::ClearAllDrafts::from_boxed_bytes(request).unwrap();
            return Ok(true.to_bytes());
        }
        let request = tl::functions::messages::SaveDraft::from_boxed_bytes(request).unwrap();
        assert_eq!(request.message, "");
        assert!(!request.no_webpage);
        match (requests, request.reply_to) {
            (1, None) => {}
            (2, Some(tl::enums::InputReplyTo::Message(reply))) => {
                assert_eq!((reply.reply_to_msg_id, reply.top_msg_id), (0, Some(5)));
            }
            (_, reply) => panic!("unexpected reply: {reply:?}"),
        }
        Ok(true.to_bytes())
    })
    .await;

    let peer = PeerId::user_unchecked(1).to_ambient_ref();
    client.delete_draft(peer, None).await.unwrap();
    client.delete_draft(peer, Some(5)).await.unwrap();
    client.clear_all_drafts().await.unwrap();
}
