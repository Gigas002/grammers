use std::net::SocketAddr;

use grammers_mtproto::transport::Transport;
use grammers_session::SessionData;
use grammers_session::storages::MemorySession;
use grammers_tl_types::Serializable;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::NoRetries;

/// A server listening in this machine, and its address.
async fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

/// A session that already has authorization keys for the datacenters at the given addresses.
fn session(dcs: &[(i32, SocketAddr)]) -> Arc<MemorySession> {
    let mut data = SessionData {
        home_dc: dcs[0].0,
        ..Default::default()
    };
    for &(id, address) in dcs {
        let SocketAddr::V4(ipv4) = address else {
            unreachable!()
        };
        data.dc_options.insert(
            id,
            DcOption {
                id,
                ipv4,
                ipv6: SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0),
                auth_key: Some([0x42; 256]),
            },
        );
    }
    Arc::new(data.into())
}

/// A running pool which does not retry requests.
fn start_pool(session: Arc<MemorySession>) -> SenderPoolHandle {
    start_pool_with(session, Default::default())
}

fn start_pool_with(session: Arc<MemorySession>, params: ConnectionParams) -> SenderPoolHandle {
    let params = ConnectionParams {
        retry_policy: Box::new(NoRetries),
        ..params
    };
    let pool = SenderPool::with_configuration(session, 1, params);
    tokio::spawn(pool.runner.run());
    pool.handle.thin
}

fn dc_option(id: i32, ip_address: &str, port: i32) -> tl::enums::DcOption {
    tl::types::DcOption {
        ipv6: false,
        media_only: false,
        tcpo_only: false,
        cdn: false,
        r#static: true,
        this_port_only: false,
        id,
        ip_address: ip_address.to_owned(),
        port,
        secret: None,
    }
    .into()
}

/// What the server says about a datacenter of the CDN.
fn cdn_dc_option(id: i32, address: SocketAddr) -> tl::enums::DcOption {
    let tl::enums::DcOption::Option(option) =
        dc_option(id, &address.ip().to_string(), address.port().into());
    tl::types::DcOption {
        cdn: true,
        r#static: false,
        ..option
    }
    .into()
}

/// Reads a packet, and returns whether it's a plain message (part of the handshake).
async fn read_is_plain(stream: &mut TcpStream) -> bool {
    let mut packet = Vec::new();
    let mut transport = transport::Full::new();
    loop {
        let mut buffer = [0; 1024];
        let n = stream.read(&mut buffer).await.unwrap();
        assert_ne!(n, 0);
        packet.extend_from_slice(&buffer[..n]);
        if let Ok(offset) = transport.unpack(&mut packet) {
            return packet[offset.data_range].starts_with(&[0; 8]);
        }
    }
}

/// For connections which the pool doesn't replace.
fn kept() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// A sender that the server already disconnected.
async fn closed_sender() -> Sender<Box<dyn Transport + Send>, mtp::Encrypted> {
    let (listener, address) = listen().await;
    let transport: Box<dyn Transport + Send> = Box::new(transport::Full::new());
    let sender = connect_with_auth(transport, ServerAddr::Tcp { address }, [0x42; 256])
        .await
        .unwrap();
    drop(listener.accept().await.unwrap());
    sender
}

// The answer to an unknown key was wrapped in another error than the one the pool looked for. The
// key was never replaced, and nothing worked again with that session.
#[tokio::test]
async fn unknown_authorization_key_is_generated_again() {
    let (listener, address) = listen().await;
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        assert!(!read_is_plain(&mut stream).await);
        stream.write_all(&(-404i32).to_le_bytes()).await.unwrap();

        let (mut stream, _) = listener.accept().await.unwrap();
        assert!(read_is_plain(&mut stream).await);
    });

    let pool = start_pool(session(&[(2, address)]));
    let request = tl::functions::help::GetNearestDc {};
    // The server closes the connection in the middle of the handshake.
    let result = pool.invoke_in_dc(2, &request).await;
    assert!(matches!(result, Err(InvocationError::Io(_))), "{result:?}");
    server.await.unwrap();
}

// An address that isn't an IP panicked, which stopped the whole pool.
#[tokio::test]
async fn datacenters_with_invalid_addresses_are_ignored() {
    let session = session(&[(2, "127.0.0.1:80".parse().unwrap())]);
    let pool = SenderPool::new(Arc::clone(&session), 1);
    let options = [
        dc_option(2, "dc2.example", 443),
        dc_option(4, "10.0.0.4", 443),
    ];
    pool.runner
        .connector
        .update_dc_options(&options)
        .await
        .unwrap();

    let ipv4 = |id| session.dc_option(id).unwrap().unwrap().ipv4.to_string();
    assert_eq!(ipv4(2), "127.0.0.1:80");
    assert_eq!(ipv4(4), "10.0.0.4:443");
}

// The old address was saved after the new one, so clients never moved to another address.
#[tokio::test]
async fn new_address_of_the_connected_datacenter_is_kept() {
    let session = session(&[(2, "127.0.0.1:80".parse().unwrap())]);
    let pool = SenderPool::new(Arc::clone(&session), 1);
    let connected = session.dc_option(2).unwrap().unwrap();
    pool.runner
        .connector
        .save_connection(connected, [0x11; 256], &[dc_option(2, "10.0.0.2", 443)])
        .await
        .unwrap();

    let saved = session.dc_option(2).unwrap().unwrap();
    assert_eq!(saved.ipv4.to_string(), "10.0.0.2:443");
    assert_eq!(saved.auth_key, Some([0x11; 256]));
}

// Only the maximum length was checked. Anything else that isn't a request panicked later, where
// it stopped the whole pool.
#[tokio::test]
async fn invalid_request_bodies_are_errors() {
    let pool = start_pool(session(&[(2, "127.0.0.1:1".parse().unwrap())]));
    for len in [0, 2, 7] {
        let result = pool.raw_invoke_in_dc(2, vec![0; len]).await;
        assert!(
            matches!(result, Err(InvocationError::Dropped(reason)) if reason.contains("body")),
            "{result:?}"
        );
    }
}

// The pool waited for each connection before looking at the next request, so a datacenter that
// didn't answer stopped the requests to all the others.
#[tokio::test]
async fn slow_datacenter_does_not_stop_the_others() {
    let (slow, slow_address) = listen().await;
    let (listener, address) = listen().await;
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        assert!(!read_is_plain(&mut stream).await);
        stream.write_all(&(-429i32).to_le_bytes()).await.unwrap();
    });

    let pool = start_pool(session(&[(2, address), (4, slow_address)]));
    let request = tl::functions::help::GetNearestDc {};
    tokio::select! {
        biased;
        result = pool.invoke_in_dc(4, &request) => panic!("finished first: {result:?}"),
        result = async {
            // Only when the pool is connecting to the slow one.
            let _stream = slow.accept().await.unwrap();
            pool.invoke_in_dc(2, &request).await
        } => assert!(
            matches!(
                result,
                Err(InvocationError::Transport(transport::Error::BadStatus { status: 429 }))
            ),
            "{result:?}"
        ),
    }
}

// There was no limit, so requests to a server that accepts connections but never answers waited
// forever.
#[tokio::test]
async fn connecting_has_a_time_limit() {
    let (_listener, address) = listen().await;
    let params = ConnectionParams {
        connect_timeout: Duration::from_millis(20),
        ..Default::default()
    };
    let pool = start_pool_with(session(&[(2, address)]), params);
    let request = tl::functions::help::GetNearestDc {};
    let results = tokio::join!(
        pool.invoke_in_dc(2, &request),
        pool.invoke_in_dc(2, &request)
    );
    for result in [results.0, results.1] {
        assert!(
            matches!(&result, Err(InvocationError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut),
            "{result:?}"
        );
    }
}

// Requests which were still in the channel when their connection failed were dropped, with an
// error that says the pool is not running and which is not retried.
#[tokio::test]
async fn requests_of_a_failed_connection_get_its_error() {
    let sender = closed_sender().await;

    let (rpc_tx, rpc_rx) = mpsc::unbounded_channel();
    let results = (0..100)
        .map(|_| {
            let (tx, rx) = oneshot::channel();
            let body = vec![0; 4];
            rpc_tx.send(Rpc { body, tx }).unwrap();
            rx
        })
        .collect::<Vec<_>>();
    let (updates_tx, _updates_rx) = mpsc::channel(1);
    run_sender(sender, rpc_rx, updates_tx, false, None, kept()).await;

    for result in results {
        let result = result.await.expect("the request was dropped");
        assert!(matches!(result, Err(InvocationError::Io(_))), "{result:?}");
    }
    assert!(rpc_tx.is_closed());
}

// With the channel full, the notice was lost like any other update. Nothing asked for the missed
// updates, or connected again, until the next request.
#[tokio::test]
async fn closed_home_connection_is_notified_with_a_full_channel() {
    let params = ConnectionParams {
        updates_channel_capacity: 1.try_into().unwrap(),
        ..Default::default()
    };
    let mut pool = SenderPool::with_configuration(Arc::new(MemorySession::default()), 1, params);
    let updates_tx = pool.runner.updates_tx.clone();
    updates_tx.try_send(UpdatesLike::MalformedUpdates).unwrap();

    let (_rpc_tx, rpc_rx) = mpsc::unbounded_channel();
    run_sender(
        closed_sender().await,
        rpc_rx,
        updates_tx,
        true,
        None,
        kept(),
    )
    .await;

    let mut received = || pool.updates.try_recv();
    assert!(matches!(received(), Ok(UpdatesLike::MalformedUpdates)));
    assert!(matches!(received(), Ok(UpdatesLike::ConnectionClosed)));
}

// Nothing was logged in the first 5 minutes of a connection, which is when it's most likely that
// a program isn't reading updates yet.
#[test]
fn first_dropped_update_is_logged() {
    let start = Instant::now();
    let mut dropped = DroppedUpdates::default();
    assert_eq!(dropped.record(start), Some(1));
    assert_eq!(dropped.record(start), None);
    assert_eq!(dropped.record(start), None);
    let later = start + UPDATES_DROPPED_LOG_COOLDOWN;
    assert_eq!(dropped.record(later), Some(3));
}

#[tokio::test]
async fn cdn_is_apart_from_a_datacenter_with_the_same_identifier() {
    let (_main, main_address) = listen().await;
    let (cdn, cdn_address) = listen().await;
    let session = session(&[(2, main_address)]);
    let params = ConnectionParams {
        retry_policy: Box::new(NoRetries),
        ..Default::default()
    };
    let pool = SenderPool::with_configuration(Arc::clone(&session), 1, params);
    pool.runner
        .connector
        .update_dc_options(&[cdn_dc_option(2, cdn_address)])
        .await
        .unwrap();
    let saved = session.dc_option(2).unwrap().unwrap();
    assert_eq!(SocketAddr::from(saved.ipv4), main_address);

    tokio::spawn(pool.runner.run());
    let server = tokio::spawn(async move {
        let (mut stream, _) = cdn.accept().await.unwrap();
        // The authorization key of the other one must not be used.
        assert!(read_is_plain(&mut stream).await);
    });
    let request = tl::functions::Ping { ping_id: 1 };
    let result = pool
        .handle
        .invoke_in_cdn(2, FileConnection::Download(0), &request)
        .await;
    assert!(matches!(result, Err(InvocationError::Io(_))), "{result:?}");
    server.await.unwrap();
}

#[tokio::test]
async fn cdn_needs_a_known_address_and_a_small_request() {
    let pool = start_pool(session(&[(2, "127.0.0.1:1".parse().unwrap())]));
    pool.set_cdn_keys(2, Vec::new());
    let request = tl::functions::Ping { ping_id: 1 };
    let result = pool
        .invoke_in_cdn(2, FileConnection::Download(0), &request)
        .await;
    assert!(
        matches!(result, Err(InvocationError::InvalidDc)),
        "{result:?}"
    );

    let kind = ConnectionKind {
        dc: Dc { id: 2, cdn: true },
        files: Some(FileConnection::Download(0)),
    };
    let result = pool.raw_invoke(kind, vec![0; MAX_REQUEST_SIZE]).await;
    assert!(
        matches!(result, Err(InvocationError::Dropped(reason)) if reason.contains("large")),
        "{result:?}"
    );
}

#[test]
fn authorization_keys_of_the_cdn_are_not_used_when_about_to_expire() {
    const HOUR: Duration = Duration::from_secs(60 * 60);

    let start = Instant::now();
    let dcs = CdnDcs::default();
    dcs.set_auth_key(2, [1; 256], start);
    assert!(dcs.get(2, start).is_none());
    dcs.set_address(DcOption {
        id: 2,
        ipv4: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 443),
        ipv6: SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 0),
        auth_key: None,
    });

    let auth_key = |hours| dcs.get(2, start + hours * HOUR).unwrap().0.auth_key;
    assert_eq!(auth_key(0), Some([1; 256]));
    // Another connection with the same key doesn't make it last longer.
    dcs.set_auth_key(2, [1; 256], start + 20 * HOUR);
    assert_eq!(auth_key(22), Some([1; 256]));
    assert_eq!(auth_key(23), None);
    dcs.set_auth_key(2, [2; 256], start + 23 * HOUR);
    assert_eq!(auth_key(24), Some([2; 256]));
}

#[test]
fn requests_to_the_cdn_say_nothing_about_the_device() {
    let params = ConnectionParams {
        device_model: "Phone".into(),
        system_version: "Linux".into(),
        app_version: "1.2.3".into(),
        system_lang_code: "ca".into(),
        lang_code: "ca".into(),
        ..Default::default()
    };
    let query = tl::functions::Ping { ping_id: 1 };
    let request = tl::functions::InvokeWithLayer {
        layer: tl::LAYER,
        query: tl::functions::InitConnection {
            api_id: 1234,
            device_model: "n/a".into(),
            system_version: "n/a".into(),
            app_version: "1.2.3".into(),
            system_lang_code: "ca".into(),
            lang_pack: "".into(),
            lang_code: "".into(),
            proxy: None,
            params: None,
            query: query.clone(),
        },
    };
    let body = cdn::with_anonymous_header(&query.to_bytes(), 1234, &params);
    assert_eq!(body, request.to_bytes());
}

/// The answer to a request that the server doesn't accept.
const FLOOD: [u8; 4] = (-429i32).to_le_bytes();

// Everything waited for the files, as there was one connection to each datacenter.
#[tokio::test]
async fn files_have_their_own_connections() {
    let (listener, address) = listen().await;
    let pool = start_pool(session(&[(2, address)]));
    let request = tl::functions::help::GetNearestDc {};
    let download = |number| pool.invoke_for_files(2, FileConnection::Download(number), &request);
    let requests = async {
        let results = tokio::join!(
            pool.invoke_in_dc(2, &request),
            download(0),
            download(1),
            pool.invoke_for_files(2, FileConnection::Upload(0), &request),
            // It's the same as before.
            download(0),
        );
        let results = [results.0, results.1, results.2, results.3, results.4];
        assert!(results.iter().all(Result::is_err), "{results:?}");
    };
    let server = async {
        let mut streams = Vec::new();
        for _ in 0..4 {
            streams.push(listener.accept().await.unwrap().0);
        }
        for stream in &mut streams {
            stream.write_all(&FLOOD).await.unwrap();
        }
    };
    tokio::join!(requests, server);
    // There isn't any other.
    tokio::select! {
        biased;
        _ = listener.accept() => panic!("too many connections"),
        () = std::future::ready(()) => {}
    }
}

// Each one would have a key, but the account is only signed in with one of them.
#[tokio::test]
async fn connections_do_not_generate_several_authorization_keys() {
    let session = session(&[(2, "127.0.0.1:1".parse().unwrap())]);
    let old_key = session.dc_option(2).unwrap().unwrap().auth_key;
    let pool = SenderPool::new(Arc::clone(&session), 1);
    let connector = pool.runner.connector;
    let dc = Dc { id: 2, cdn: false };

    let mut first = None;
    assert_eq!(
        connector.lock_auth_key(dc, &mut first).await.unwrap(),
        old_key
    );
    // It can be asked for again, after failing with another address.
    assert_eq!(
        connector.lock_auth_key(dc, &mut first).await.unwrap(),
        old_key
    );

    let mut second = None;
    let mut waiting = pin!(connector.lock_auth_key(dc, &mut second));
    tokio::select! {
        biased;
        _ = &mut waiting => panic!("two keys at the same time"),
        () = std::future::ready(()) => {}
    }
    // Other datacenters don't have to wait.
    let mut other = None;
    let cdn = Dc { id: 2, cdn: true };
    let result = connector.lock_auth_key(cdn, &mut other).await;
    assert!(matches!(result, Err(InvocationError::InvalidDc)));

    let connected = session.dc_option(2).unwrap().unwrap();
    connector
        .save_connection(connected, [0x11; 256], &[])
        .await
        .unwrap();
    drop(first);
    assert_eq!(waiting.await.unwrap(), Some([0x11; 256]));
}

/// A sender whose server doesn't answer, and the server's side of the connection.
async fn open_sender() -> (EncryptedSender, TcpStream) {
    let (listener, address) = listen().await;
    let transport: Box<dyn Transport + Send> = Box::new(transport::Full::new());
    let sender = connect_with_auth(transport, ServerAddr::Tcp { address }, [0x42; 256])
        .await
        .unwrap();
    (sender, listener.accept().await.unwrap().0)
}

#[tokio::test]
async fn connections_for_files_are_closed_if_they_are_not_used() {
    let (sender, _stream) = open_sender().await;
    let (rpc_tx, rpc_rx) = mpsc::unbounded_channel();
    let updates_tx = mpsc::channel(1).0;
    run_sender(
        sender,
        rpc_rx,
        updates_tx,
        false,
        Some(Duration::ZERO),
        kept(),
    )
    .await;
    assert!(rpc_tx.is_closed());

    // Requests are still answered, even if they arrive at the last moment.
    let (sender, mut stream) = open_sender().await;
    let (rpc_tx, rpc_rx) = mpsc::unbounded_channel();
    let (tx, rx) = oneshot::channel();
    let body = tl::functions::Ping { ping_id: 1 }.to_bytes();
    rpc_tx.send(Rpc { body, tx }).unwrap();
    let updates_tx = mpsc::channel(1).0;
    let server = async {
        assert!(!read_is_plain(&mut stream).await);
        stream.write_all(&FLOOD).await.unwrap();
    };
    let run = run_sender(
        sender,
        rpc_rx,
        updates_tx,
        false,
        Some(Duration::ZERO),
        kept(),
    );
    tokio::join!(run, server);
    let result = rx.await.expect("the request was dropped");
    assert!(
        matches!(result, Err(InvocationError::Transport(_))),
        "{result:?}"
    );
}

// The client only asks for the updates it missed if it knows that the connection closed.
#[tokio::test]
async fn replaced_connections_say_that_they_closed() {
    for is_replaced in [true, false] {
        let (sender, _stream) = open_sender().await;
        let (rpc_tx, rpc_rx) = mpsc::unbounded_channel();
        let (tx, rx) = oneshot::channel();
        let body = tl::functions::Ping { ping_id: 1 }.to_bytes();
        rpc_tx.send(Rpc { body, tx }).unwrap();
        drop(rpc_tx);

        let (updates_tx, mut updates_rx) = mpsc::channel(1);
        let is_replaced_flag = Arc::new(AtomicBool::new(is_replaced));
        run_sender(sender, rpc_rx, updates_tx, true, None, is_replaced_flag).await;
        let (result, update) = (rx.await, updates_rx.try_recv());
        if is_replaced {
            assert!(
                matches!(&result, Ok(Err(InvocationError::Io(error)))
                    if error.kind() == std::io::ErrorKind::ConnectionAborted),
                "{result:?}"
            );
            assert!(matches!(update, Ok(UpdatesLike::ConnectionClosed)));
        } else {
            assert!(result.is_err(), "{result:?}");
            assert!(update.is_err());
        }
    }
}

#[cfg(feature = "proxy")]
#[tokio::test]
async fn proxies_can_be_changed_while_connected() {
    use crate::{ProxyConfig, ProxyPool};

    let http_proxy = |address: SocketAddr| ProxyConfig::Http {
        host: address.ip().to_string(),
        port: address.port(),
        username: None,
        password: None,
        http_only: true,
    };
    let (direct, direct_address) = listen().await;
    let (first, first_address) = listen().await;
    let (second, second_address) = listen().await;
    let proxies = ProxyPool::new(vec![http_proxy(first_address)]);
    let params = ConnectionParams {
        proxy_pool: Some(proxies.clone()),
        ..Default::default()
    };
    let pool = start_pool_with(session(&[(2, direct_address)]), params);
    let request = tl::functions::help::GetNearestDc {};

    let changes = [
        (first, Some(vec![http_proxy(second_address)])),
        (second, Some(Vec::new())),
        (direct, None),
    ];
    for (listener, next) in changes {
        let server = async {
            let _stream = listener.accept().await.unwrap();
            if let Some(next) = next {
                proxies.replace(next);
            }
            // The server never answers, so this is what stops the request.
            assert!(pool.reconnect());
            std::future::pending().await
        };
        tokio::select! {
            result = pool.invoke_in_dc(2, &request) => {
                assert!(matches!(result, Err(InvocationError::Io(_))), "{result:?}");
            }
            () = server => {}
        }
    }
}
