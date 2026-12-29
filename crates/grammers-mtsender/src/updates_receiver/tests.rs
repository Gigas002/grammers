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

/// A receiver for the updates of a logged-in account.
///
/// The runner has to be kept, or requests would fail. It's not running, so they're never answered.
async fn receiver() -> (UpdatesReceiver, SenderPoolRunner) {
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
    let receiver = UpdatesReceiver::create(
        pool.handle.thin,
        pool.handle.session,
        pool.updates,
        UpdatesConfiguration { catch_up: false },
    )
    .await
    .unwrap();
    (receiver, pool.runner)
}

#[tokio::test]
async fn cancelled_next_still_has_to_get_the_state() {
    let (mut receiver, _runner) = receiver().await;
    receiver.should_get_state = true;

    // An elapsed timeout still polls the future once, which sends the request.
    assert!(timeout(Duration::ZERO, receiver.next()).await.is_err());

    assert!(receiver.should_get_state);
}
