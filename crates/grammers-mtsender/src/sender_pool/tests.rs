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
    run_sender(sender, rpc_rx, updates_tx, false).await;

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
    run_sender(closed_sender().await, rpc_rx, updates_tx, true).await;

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
    let result = pool.handle.invoke_in_cdn(2, &request).await;
    assert!(matches!(result, Err(InvocationError::Io(_))), "{result:?}");
    server.await.unwrap();
}

#[tokio::test]
async fn cdn_needs_a_known_address_and_a_small_request() {
    let pool = start_pool(session(&[(2, "127.0.0.1:1".parse().unwrap())]));
    pool.set_cdn_keys(2, Vec::new());
    let request = tl::functions::Ping { ping_id: 1 };
    let result = pool.invoke_in_cdn(2, &request).await;
    assert!(
        matches!(result, Err(InvocationError::InvalidDc)),
        "{result:?}"
    );

    let dc = Dc { id: 2, cdn: true };
    let result = pool.raw_invoke(dc, vec![0; MAX_REQUEST_SIZE]).await;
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
