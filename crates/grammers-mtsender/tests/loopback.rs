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

#[cfg(feature = "proxy")]
#[tokio::test]
async fn loopback_http_connect_proxy_auth_and_rejections() {
    // 1. Authorized HTTP CONNECT tunnel relaying a real plain MTProto ReqPqMulti -> ResPq.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    let target_addr: std::net::SocketAddr = "192.0.2.10:443".parse().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut req_buf = Vec::new();
        let mut chunk = [0u8; 512];
        while !req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = socket.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            req_buf.extend_from_slice(&chunk[..n]);
        }
        let req_text = std::str::from_utf8(&req_buf).unwrap();
        assert!(
            req_text.starts_with("CONNECT 192.0.2.10:443 HTTP/1.1\r\n"),
            "unexpected request: {req_text}"
        );
        // Basic base64("alice:s3cr3t") == "YWxpY2U6czNjcjN0"
        assert!(
            req_text.contains("Proxy-Authorization: Basic YWxpY2U6czNjcjN0\r\n"),
            "missing Basic auth header: {req_text}"
        );

        socket
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .unwrap();
        socket.flush().await.unwrap();

        let mut t = transport::Full::new();
        let mut raw = Vec::new();
        let rx = loop {
            let n = socket.read(&mut chunk).await.unwrap();
            assert!(n > 0);
            raw.extend_from_slice(&chunk[..n]);
            if let Ok(unpacked) = t.unpack(&mut raw) {
                break unpacked;
            }
        };
        let body = &raw[rx.data_range];
        let req = functions::ReqPqMulti::from_bytes(&body[24..]).unwrap();

        let resp_tl = enums::ResPq::Pq(types::ResPq {
            nonce: req.nonce,
            server_nonce: [0x77u8; 16],
            pq: 1470626929934143021u64.to_be_bytes().to_vec(),
            server_public_key_fingerprints: vec![-3414540481677951611],
        })
        .to_bytes();

        let mut plain_reply = Vec::with_capacity(20 + resp_tl.len());
        plain_reply.extend_from_slice(&0i64.to_le_bytes());
        plain_reply.extend_from_slice(&1i64.to_le_bytes());
        plain_reply.extend_from_slice(&(resp_tl.len() as u32).to_le_bytes());
        plain_reply.extend_from_slice(&resp_tl);

        let mut out = grammers_mtproto::DequeBuffer::with_capacity(128, 32);
        out.extend_back(&plain_reply);
        t.pack(&mut out);
        socket.write_all(out.as_ref()).await.unwrap();
        socket.flush().await.unwrap();
    });

    let proxy_url = format!("http://alice:s3cr3t@{proxy_addr}");
    let addr = ServerAddr::Proxied {
        address: target_addr,
        proxy: proxy_url,
    };
    // Verify Debug output redacts proxy credentials.
    let debug_str = format!("{addr:?}");
    assert!(
        !debug_str.contains("s3cr3t"),
        "proxy secret leaked in Debug"
    );

    let mut sender = Sender::connect(transport::Full::new(), mtp::Plain::new(), addr)
        .await
        .unwrap();
    let enums::ResPq::Pq(pq) = sender
        .invoke(&functions::ReqPqMulti { nonce: [0x33; 16] })
        .await
        .unwrap();
    assert_eq!(pq.nonce, [0x33; 16]);
    assert_eq!(pq.server_nonce, [0x77; 16]);
    server.await.unwrap();

    // 2. HTTP 407 Proxy Authentication Required -> PermissionDenied.
    let listener_407 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr_407 = listener_407.local_addr().unwrap();
    let server_407 = tokio::spawn(async move {
        let (mut socket, _) = listener_407.accept().await.unwrap();
        let mut buf = [0u8; 256];
        let _ = socket.read(&mut buf).await;
        let _ = socket
            .write_all(b"HTTP/1.1 407 Proxy Auth Required\r\n\r\n")
            .await;
    });
    let err = Sender::connect(
        transport::Full::new(),
        mtp::Plain::new(),
        ServerAddr::Proxied {
            address: target_addr,
            proxy: format!("http://{addr_407}"),
        },
    )
    .await
    .err()
    .expect("expected 407 error");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
    server_407.await.unwrap();
}

#[cfg(feature = "proxy")]
#[tokio::test]
async fn loopback_mtproto_proxy_url_parsing_and_handshake() {
    let secret_16 = "71".repeat(16);
    let secret_dd = format!("dd{}", "71".repeat(16));

    // Verify URL detection and invalid secret rejection.
    assert!(grammers_mtsender::is_mtproxy_url(&format!(
        "mtproto://{secret_16}@127.0.0.1:443"
    )));
    assert!(grammers_mtsender::is_mtproxy_url(&format!(
        "tg://proxy?server=127.0.0.1&port=443&secret={secret_dd}"
    )));
    assert!(!grammers_mtsender::is_mtproxy_url("http://127.0.0.1:8080"));
    assert!(
        grammers_mtsender::transport_for_proxy("mtproto://badsecret@127.0.0.1:443", 2).is_err()
    );

    // Connect through loopback with both standard 16-byte and dd-prefixed 17-byte secrets.
    for proxy_fmt in [
        format!("mtproto://{secret_16}@{{addr}}"),
        format!("mtproxy://{{addr}}?secret={secret_dd}"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = listener.local_addr().unwrap();
        let proxy_url = proxy_fmt.replace("{addr}", &proxy_addr.to_string());

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            // Client must send at least the 64-byte obfuscated init header + encrypted payload.
            let mut head = [0u8; 64];
            socket.read_exact(&mut head).await.unwrap();
            assert_ne!(head[0], 0xef);
            assert_ne!(&head[4..8], &[0u8; 4]);
            let _ = socket.shutdown().await;
        });

        let transport = grammers_mtsender::transport_for_proxy(&proxy_url, 2).unwrap();
        let mut sender = Sender::connect(
            transport,
            mtp::Plain::new(),
            ServerAddr::Proxied {
                address: "192.0.2.10:443".parse().unwrap(),
                proxy: proxy_url,
            },
        )
        .await
        .unwrap();
        // Server closes after validating the 64-byte obfuscated handshake header.
        let err = sender
            .invoke(&functions::ReqPqMulti { nonce: [0x44; 16] })
            .await
            .unwrap_err();
        assert!(matches!(err, InvocationError::Io(_)), "{err:?}");
        server.await.unwrap();
    }
}
