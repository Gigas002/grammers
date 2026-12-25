// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Offline loopback tests for `grammers-mtsender`: framing round-trip,
//! abrupt disconnect/reconnect recovery, and retry policy behavior.

use std::num::NonZeroU32;
use std::ops::ControlFlow;
use std::time::Duration;

use grammers_mtproto::mtp;
use grammers_mtproto::transport::{self, Transport};
use grammers_mtsender::{
    AutoSleep, InvocationError, NoRetries, RetryContext, RetryPolicy, RpcError, Sender, ServerAddr,
};
use grammers_tl_types::{Deserializable, Serializable, enums, functions, types};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn loopback_plain_invoke_and_reconnect_after_reset() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        // First connection: drop immediately to simulate abrupt peer reset.
        let (mut first, _) = listener.accept().await.unwrap();
        let _ = first.shutdown().await;
        drop(first);

        // Second connection: read one Full-transport plain ReqPqMulti and reply with ResPq.
        let (mut second, _) = listener.accept().await.unwrap();
        let mut t = transport::Full::new();
        let mut raw = Vec::new();
        let mut buf = [0u8; 512];
        let rx = loop {
            let n = second.read(&mut buf).await.unwrap();
            assert!(n > 0);
            raw.extend_from_slice(&buf[..n]);
            if let Ok(unpacked) = t.unpack(&mut raw) {
                break unpacked;
            }
        };
        let body = &raw[rx.data_range];
        // Plain MTProto header: 8-byte auth_key_id (0) + 8-byte msg_id + 4-byte len + 4-byte constructor_id + fields.
        assert_eq!(&body[..8], &[0u8; 8]);
        let req = functions::ReqPqMulti::from_bytes(&body[24..]).unwrap();

        let resp_tl = enums::ResPq::Pq(types::ResPq {
            nonce: req.nonce,
            server_nonce: [0x5Au8; 16],
            pq: 1470626929934143021u64.to_be_bytes().to_vec(),
            server_public_key_fingerprints: vec![-3414540481677951611],
        })
        .to_bytes();

        let mut plain_reply = Vec::with_capacity(20 + resp_tl.len());
        plain_reply.extend_from_slice(&0i64.to_le_bytes()); // auth_key_id = 0
        plain_reply.extend_from_slice(&1i64.to_le_bytes()); // server msg_id
        plain_reply.extend_from_slice(&(resp_tl.len() as u32).to_le_bytes());
        plain_reply.extend_from_slice(&resp_tl);

        let mut out = grammers_mtproto::DequeBuffer::with_capacity(128, 32);
        out.extend_back(&plain_reply);
        t.pack(&mut out);
        second.write_all(out.as_ref()).await.unwrap();
        second.flush().await.unwrap();
    });

    // Connection 1 fails cleanly on abrupt EOF.
    let mut s1 = Sender::connect(
        transport::Full::new(),
        mtp::Plain::new(),
        ServerAddr::Tcp { address: addr },
    )
    .await
    .unwrap();
    let err = s1
        .invoke(&functions::ReqPqMulti { nonce: [0x11; 16] })
        .await
        .unwrap_err();
    assert!(matches!(err, InvocationError::Io(_)), "{err:?}");

    // Reconnect succeeds and parses the response cleanly.
    let mut s2 = Sender::connect(
        transport::Full::new(),
        mtp::Plain::new(),
        ServerAddr::Tcp { address: addr },
    )
    .await
    .unwrap();
    let resp = s2
        .invoke(&functions::ReqPqMulti { nonce: [0x22; 16] })
        .await
        .unwrap();
    let enums::ResPq::Pq(pq) = resp;
    assert_eq!(pq.nonce, [0x22; 16]);
    assert_eq!(pq.server_nonce, [0x5A; 16]);

    server.await.unwrap();
}

#[test]
fn retry_policies_honor_flood_wait_threshold_and_io_limits() {
    let no = NoRetries;
    let ctx_flood_small = RetryContext {
        fail_count: NonZeroU32::new(1).unwrap(),
        slept_so_far: Duration::ZERO,
        error: InvocationError::Rpc(RpcError {
            code: 420,
            name: "FLOOD_WAIT".into(),
            value: Some(5),
            caused_by: None,
        }),
    };
    assert_eq!(no.should_retry(&ctx_flood_small), ControlFlow::Break(()));

    let auto = AutoSleep::default();
    assert_eq!(
        auto.should_retry(&ctx_flood_small),
        ControlFlow::Continue(Duration::from_secs(5))
    );

    let ctx_flood_huge = RetryContext {
        fail_count: NonZeroU32::new(1).unwrap(),
        slept_so_far: Duration::ZERO,
        error: InvocationError::Rpc(RpcError {
            code: 420,
            name: "FLOOD_WAIT".into(),
            value: Some(600),
            caused_by: None,
        }),
    };
    assert_eq!(auto.should_retry(&ctx_flood_huge), ControlFlow::Break(()));

    let ctx_permanent = RetryContext {
        fail_count: NonZeroU32::new(1).unwrap(),
        slept_so_far: Duration::ZERO,
        error: InvocationError::Rpc(RpcError {
            code: 400,
            name: "PEER_ID_INVALID".into(),
            value: None,
            caused_by: None,
        }),
    };
    assert_eq!(auto.should_retry(&ctx_permanent), ControlFlow::Break(()));
}
