use grammers_mtproto::transport;
use tokio::net::TcpListener;

use super::*;

/// A sender connected to a server that never answers.
async fn silent_sender() -> (Sender<transport::Full, mtp::Encrypted>, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let addr = ServerAddr::Tcp { address };
    let sender = connect_with_auth(transport::Full::new(), addr, [0x42; 256])
        .await
        .unwrap();
    (sender, listener)
}

/// Serializes a request, and returns its identifier and where its result will arrive.
fn serialize_request(
    sender: &mut Sender<transport::Full, mtp::Encrypted>,
) -> (MsgId, oneshot::Receiver<Result<Vec<u8>, InvocationError>>) {
    let (tx, rx) = oneshot::channel();
    sender.enqueue_body(vec![0; 4], tx);
    sender.try_fill_write();
    match &sender.requests.last().unwrap().state {
        RequestState::Serialized(pair) => (pair.msg_id, rx),
        _ => panic!("the request was not serialized"),
    }
}

// A result too short to have a constructor was asserted, and a panic here stops the whole pool.
// The same happened with an answer for a request which was not sent yet.
#[tokio::test]
async fn unexpected_answers_fail_the_request() {
    let (mut sender, _listener) = silent_sender().await;

    let (msg_id, mut rx) = serialize_request(&mut sender);
    let written = sender.state.io_buffers().1.len();
    sender.on_net_write(written);
    sender.process_result(mtp::RpcResult {
        msg_id,
        body: vec![1, 2],
    });
    let result = rx.try_recv().unwrap();
    assert!(
        matches!(
            result,
            Err(InvocationError::Deserialize(
                mtp::DeserializeError::MessageBufferTooSmall
            ))
        ),
        "{result:?}"
    );

    let (msg_id, mut rx) = serialize_request(&mut sender);
    sender.process_bad_message(mtp::BadMessage { msg_id, code: 64 });
    let result = rx.try_recv().unwrap();
    assert!(
        matches!(result, Err(InvocationError::Dropped(_))),
        "{result:?}"
    );
}

// Pings were sent and nobody looked for the answers, so requests made after the network was lost
// waited until the system gave up on the connection.
#[tokio::test]
async fn unanswered_ping_fails_the_connection() {
    let (mut sender, _listener) = silent_sender().await;

    assert!(sender.on_ping_timeout().is_ok());
    // The start of a packet, which counts as an answer.
    assert!(sender.on_net_read(1).unwrap().is_empty());
    assert!(sender.on_ping_timeout().is_ok());

    let error = sender.on_ping_timeout().unwrap_err();
    assert!(
        matches!(&error, ReadError::Io(e) if e.kind() == io::ErrorKind::TimedOut),
        "{error:?}"
    );
}
