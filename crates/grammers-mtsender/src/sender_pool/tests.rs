use std::net::SocketAddr;

use grammers_mtproto::transport::Transport;
use grammers_session::SessionData;
use grammers_session::storages::MemorySession;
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
    let params = ConnectionParams {
        retry_policy: Box::new(NoRetries),
        ..Default::default()
    };
    let pool = SenderPool::with_configuration(session, 1, params);
    tokio::spawn(pool.runner.run());
    pool.handle.thin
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
