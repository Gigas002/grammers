// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types::{self as tl, Identifiable, Serializable};

use crate::Client;
use crate::test_server;

fn user() -> PeerRef {
    PeerId::user_unchecked(1).to_ambient_ref()
}

/// A client whose requests have to be sent 3 times, and the ones that it sent.
async fn client() -> (Client, Arc<Mutex<Vec<Vec<u8>>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let mut requests = received.lock().unwrap();
        requests.push(request.to_vec());
        let affected = tl::types::messages::AffectedHistory {
            pts: 1,
            pts_count: 0,
            offset: 300 - 100 * requests.len() as i32,
        };
        Ok(tl::enums::messages::AffectedHistory::from(affected).to_bytes())
    })
    .await;
    (client, requests)
}

/// Whether the same request was sent 3 times. They are forgotten, to check others.
fn is_complete<R: Identifiable>(requests: &Mutex<Vec<Vec<u8>>>) -> bool {
    let requests = std::mem::take(&mut *requests.lock().unwrap());
    requests.len() == 3
        && requests[0].starts_with(&R::CONSTRUCTOR_ID.to_le_bytes())
        && requests.iter().all(|request| *request == requests[0])
}

#[tokio::test]
async fn long_histories_are_changed_completely() {
    use tl::functions::messages;
    let (client, requests) = client().await;

    client.unpin_all_messages(user()).await.unwrap();
    assert!(is_complete::<messages::UnpinAllMessages>(&requests));

    client.read_mentions(user(), Some(2)).await.unwrap();
    assert!(is_complete::<messages::ReadMentions>(&requests));

    client.clear_mentions(user()).await.unwrap();
    assert!(is_complete::<messages::ReadMentions>(&requests));

    client.delete_dialog(user()).await.unwrap();
    assert!(is_complete::<messages::DeleteHistory>(&requests));

    #[cfg(feature = "topics")]
    {
        client.delete_topic_history(user(), 2).await.unwrap();
        assert!(is_complete::<messages::DeleteTopicHistory>(&requests));
    }
}
