// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::time::Duration;

use grammers_session::Session;
use grammers_session::storages::MemorySession;
use tokio::time::timeout;

use super::*;
use crate::{SenderPool, SenderPoolRunner};

const SELF_ID: i64 = 1234;

/// A receiver for the updates of a logged-in account, and the channel to send them.
///
/// The runner has to be kept, or requests would fail. It's not running, so they're never answered.
async fn receiver() -> (UpdatesReceiver, mpsc::Sender<UpdatesLike>, SenderPoolRunner) {
    let session = Arc::new(MemorySession::default());
    session
        .cache_peer(PeerInfo::User {
            id: SELF_ID,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        })
        .await
        .unwrap();
    let pool = SenderPool::new(session, 1);
    let (updates_tx, updates_rx) = mpsc::channel(1);
    let receiver = UpdatesReceiver::create(
        pool.handle.thin,
        pool.handle.session,
        updates_rx,
        UpdatesConfiguration { catch_up: false },
    )
    .await
    .unwrap();
    (receiver, updates_tx, pool.runner)
}

#[tokio::test]
async fn cancelled_next_still_has_to_get_the_state() {
    let (mut receiver, _updates, _runner) = receiver().await;
    assert!(receiver.should_get_state);

    // An elapsed timeout still polls the future once, which sends the request.
    assert!(timeout(Duration::ZERO, receiver.next()).await.is_err());

    assert!(receiver.should_get_state);
}

#[tokio::test]
async fn messages_sent_to_self_have_the_real_peer() {
    let (mut receiver, updates, _runner) = receiver().await;
    receiver.should_get_state = false;
    updates
        .send(UpdatesLike::ShortSentMessage {
            request: tl::functions::messages::SendMessage {
                no_webpage: false,
                silent: false,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: tl::enums::InputPeer::PeerSelf,
                reply_to: None,
                message: "hi".to_owned(),
                random_id: 1,
                reply_markup: None,
                entities: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
                rich_message: None,
            },
            update: tl::types::UpdateShortSentMessage {
                out: true,
                id: 2,
                pts: 3,
                pts_count: 1,
                date: 4,
                media: None,
                entities: None,
                ttl_period: None,
            },
        })
        .await
        .unwrap();

    let (updates, _, _) = receiver.next().await.unwrap();

    let [(tl::enums::Update::NewMessage(update), _)] = updates.as_slice() else {
        panic!("unexpected updates: {updates:?}")
    };
    let tl::enums::Message::Message(message) = &update.message else {
        panic!("unexpected message: {:?}", update.message)
    };
    assert_eq!(message.message, "hi");
    assert_eq!(
        message.peer_id,
        tl::types::PeerUser { user_id: SELF_ID }.into()
    );
}
