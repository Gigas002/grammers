// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

#[test]
fn proxy_config_parses_and_formats_all_variants() {
    let socks = ProxyConfig::from_url("socks5://alice:s3cr3t@127.0.0.1:1080").unwrap();
    assert_eq!(
        socks,
        ProxyConfig::Socks5 {
            host: "127.0.0.1".into(),
            port: 1080,
            username: Some("alice".into()),
            password: Some("s3cr3t".into()),
        }
    );
    assert_eq!(socks.to_url(), "socks5://alice:s3cr3t@127.0.0.1:1080");

    let http = ProxyConfig::from_url("http://127.0.0.1:8080?http_only=1").unwrap();
    assert!(http.is_http_only());
    assert_eq!(http.to_url(), "http://127.0.0.1:8080?http_only=1");

    let http_connect = ProxyConfig::from_url("http://bob:pw@127.0.0.1:8080").unwrap();
    assert!(!http_connect.is_http_only());
    assert_eq!(http_connect.to_url(), "http://bob:pw@127.0.0.1:8080");

    let secret = "0123456789abcdef0123456789abcdef";
    let mtp = ProxyConfig::from_url(&format!("mtproto://{secret}@127.0.0.1:443")).unwrap();
    assert!(mtp.is_mtproto());
    assert_eq!(mtp.to_url(), format!("mtproto://{secret}@127.0.0.1:443"));
}

#[test]
fn proxy_config_and_pool_debug_redact_credentials() {
    let socks = ProxyConfig::Socks5 {
        host: "proxy.example".into(),
        port: 1080,
        username: Some("user".into()),
        password: Some("ULTRA_SECRET_PASS".into()),
    };
    let mtp = ProxyConfig::MtProto {
        host: "mtp.example".into(),
        port: 443,
        secret: "deadbeefdeadbeefdeadbeefdeadbeef".into(),
    };
    let pool = ProxyPool::new(vec![socks.clone(), mtp.clone()]);
    let dbg = format!("{socks:?} {mtp:?} {pool:?}");
    assert!(!dbg.contains("ULTRA_SECRET_PASS"), "{dbg}");
    assert!(!dbg.contains("deadbeef"), "{dbg}");
    assert!(dbg.contains("[REDACTED]"), "{dbg}");
}

#[tokio::test]
async fn ping_proxy_measures_http_connect_and_http_only_and_mtproto_loopback() {
    // 1. HTTP CONNECT loopback server.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 512];
        let _ = sock.read(&mut buf).await.unwrap();
        sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .unwrap();
    });

    let target = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443));
    let http_connect = ProxyConfig::Http {
        host: "127.0.0.1".into(),
        port: proxy_port,
        username: None,
        password: None,
        http_only: false,
    };
    let rtt = ping_proxy(&http_connect, target, Duration::from_secs(2))
        .await
        .unwrap();
    assert!(rtt < Duration::from_secs(2));
    server.await.unwrap();

    // 2. HTTP http_only loopback server (must not send CONNECT).
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http_only_port = listener2.local_addr().unwrap().port();
    let server2 = tokio::spawn(async move {
        let (_sock, _) = listener2.accept().await.unwrap();
    });
    let http_only = ProxyConfig::Http {
        host: "127.0.0.1".into(),
        port: http_only_port,
        username: None,
        password: None,
        http_only: true,
    };
    let rtt2 = ping_proxy(&http_only, target, Duration::from_secs(2))
        .await
        .unwrap();
    assert!(rtt2 < Duration::from_secs(2));
    server2.await.unwrap();
}

#[test]
fn proxy_pool_rotates_and_invokes_failover_hook() {
    let p1 = ProxyConfig::MtProto {
        host: "a.example".into(),
        port: 443,
        secret: "00112233445566778899aabbccddeeff".into(),
    };
    let p2 = ProxyConfig::Http {
        host: "b.example".into(),
        port: 8080,
        username: None,
        password: None,
        http_only: true,
    };

    let switches = Arc::new(AtomicUsize::new(0));
    let switches_cb = switches.clone();
    let pool = ProxyPool::new(vec![p1.clone(), p2.clone()]).with_failover_hook(move |_, _, _| {
        switches_cb.fetch_add(1, Ordering::SeqCst);
    });

    assert_eq!(pool.current(), Some(p1.clone()));
    assert_eq!(pool.ordered_candidates(), vec![p1.clone(), p2.clone()]);

    let err = io::Error::new(ErrorKind::ConnectionRefused, "refused");
    assert_eq!(pool.advance_on_error(&err), Some(p2.clone()));
    assert_eq!(pool.current(), Some(p2.clone()));
    assert_eq!(pool.ordered_candidates(), vec![p2, p1.clone()]);
    assert_eq!(switches.load(Ordering::SeqCst), 1);

    // Wraps around back to p1.
    assert_eq!(pool.advance_on_error(&err), Some(p1));
    assert_eq!(switches.load(Ordering::SeqCst), 2);
}

// The credentials were written as they are. The pool connects using this URL, so proxies with
// characters such as `@`, `:` or `/` in the password could not be used, or got another password.
#[test]
fn credentials_with_special_characters_survive_the_url() {
    for scheme in ["socks5", "http"] {
        for password in ["p@ss:w/rd#1?", "100%", "ünï çødé"] {
            let parsed =
                ProxyConfig::from_url(&format!("{scheme}://user:x@127.0.0.1:1080")).unwrap();
            let config = match parsed {
                ProxyConfig::Socks5 { host, port, .. } => ProxyConfig::Socks5 {
                    host,
                    port,
                    username: Some("us@er".to_owned()),
                    password: Some(password.to_owned()),
                },
                ProxyConfig::Http { host, port, .. } => ProxyConfig::Http {
                    host,
                    port,
                    username: Some("us@er".to_owned()),
                    password: Some(password.to_owned()),
                    http_only: true,
                },
                ProxyConfig::MtProto { .. } => unreachable!(),
            };
            let again = ProxyConfig::from_url(&config.to_url()).unwrap();
            assert!(again == config, "{}", config.to_url());
        }
    }
}
