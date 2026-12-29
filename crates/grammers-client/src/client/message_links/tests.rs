// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::PeerId;
use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server;

/// Links to a message in an album, as Telegram makes them.
async fn client() -> Client {
    test_server::client(|_, request| {
        let request = tl::functions::channels::ExportMessageLink::from_boxed_bytes(request);
        let request = request.unwrap();
        let mut link = match (request.id, request.thread) {
            (1, false) => "https://t.me/name/1".to_owned(),
            (1, true) => "https://t.me/name/5/1".to_owned(),
            (2, true) => "https://t.me/name/9?comment=2".to_owned(),
            _ => "https://t.me/c/10/3".to_owned(),
        };
        if !request.grouped {
            link.push(if link.contains('?') { '&' } else { '?' });
            link.push_str("single");
        }
        let html = if request.id == 3 { "" } else { "<script>" }.to_owned();
        let link = tl::types::ExportedMessageLink { link, html };
        Ok(tl::enums::ExportedMessageLink::from(link).to_bytes())
    })
    .await
}

#[tokio::test]
async fn links_have_every_option() {
    let client = client().await;
    let chat = PeerId::channel_unchecked(10).to_ambient_ref();
    let options = LinkOptions::new;
    let seconds = Duration::from_secs;
    let cases = [
        (1, options(), "name/1"),
        (1, options().single(true), "name/1?single"),
        (1, options().in_thread(true), "name/5/1"),
        (
            2,
            options().in_thread(true).single(true),
            "name/9?comment=2&single",
        ),
        (3, options(), "c/10/3"),
        (1, options().timestamp(seconds(59)), "name/1?single&t=59"),
        (1, options().timestamp(seconds(60)), "name/1?single&t=1m0s"),
        (
            1,
            options().timestamp(seconds(3723)),
            "name/1?single&t=1h2m3s",
        ),
        // It's the same as without it.
        (1, options().timestamp(Duration::from_millis(900)), "name/1"),
        (1, options().task(4), "name/1?task=4"),
        (1, options().poll_option([0xff, 0xfe]), "name/1?option=__4"),
        (
            2,
            options().in_thread(true).task(4).timestamp(seconds(5)),
            "name/9?comment=2&single&t=5&task=4",
        ),
    ];
    for (id, options, expected) in cases {
        let link = client.message_link(chat, id, options).await.unwrap();
        assert_eq!(link, format!("https://t.me/{expected}"));
    }
}

#[tokio::test]
async fn some_messages_have_no_link_or_code() {
    let client = client().await;
    let chat = PeerId::channel_unchecked(10).to_ambient_ref();
    let code = client.message_embed_code(chat, 1, false).await.unwrap();
    assert_eq!(code, "<script>");
    assert!(client.message_embed_code(chat, 3, false).await.is_err());

    for id in [PeerId::user_unchecked(1), PeerId::chat_unchecked(1)] {
        let link = client.message_link(id.to_ambient_ref(), 1, LinkOptions::new());
        assert!(matches!(link.await, Err(InvocationError::Dropped(_))));
    }
}
