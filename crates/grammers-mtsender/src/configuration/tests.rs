use std::io;

use super::*;

fn flood_ctx(fail_count: u32, seconds: u32) -> RetryContext {
    RetryContext {
        fail_count: NonZeroU32::new(fail_count).unwrap(),
        slept_so_far: Duration::ZERO,
        error: InvocationError::Rpc(RpcError {
            code: 420,
            name: "FLOOD_WAIT".to_string(),
            value: Some(seconds),
            caused_by: None,
        }),
    }
}

fn io_ctx(fail_count: u32) -> RetryContext {
    RetryContext {
        fail_count: NonZeroU32::new(fail_count).unwrap(),
        slept_so_far: Duration::ZERO,
        error: InvocationError::Io(io::Error::new(io::ErrorKind::ConnectionReset, "reset")),
    }
}

#[test]
fn defaults_are_sane() {
    let params = ConnectionParams::default();
    assert!(!params.device_model.is_empty());
    assert!(!params.system_version.is_empty());
    assert!(!params.app_version.is_empty());
    assert!(!params.system_lang_code.is_empty());
    assert!(!params.lang_code.is_empty());
    assert!(!params.use_ipv6);
    assert_eq!(params.updates_channel_capacity.get(), 100);

    let updates = UpdatesConfiguration::default();
    assert!(!updates.catch_up);
}

#[test]
fn no_retries_always_breaks() {
    assert_eq!(
        NoRetries.should_retry(&flood_ctx(1, 5)),
        ControlFlow::Break(())
    );
    assert_eq!(NoRetries.should_retry(&io_ctx(1)), ControlFlow::Break(()));
}

#[test]
fn auto_sleep_enforces_tries_and_threshold() {
    let policy = AutoSleep {
        tries: NonZeroU32::new(2).unwrap(),
        threshold: Duration::from_secs(30),
        io_errors_as_flood_of: Some(Duration::from_secs(45)),
    };

    // Flood wait at or below threshold retries up to `tries`.
    assert_eq!(
        policy.should_retry(&flood_ctx(1, 30)),
        ControlFlow::Continue(Duration::from_secs(30))
    );
    assert_eq!(
        policy.should_retry(&flood_ctx(2, 5)),
        ControlFlow::Continue(Duration::from_secs(5))
    );
    // Exceeding tries breaks.
    assert_eq!(
        policy.should_retry(&flood_ctx(3, 5)),
        ControlFlow::Break(())
    );
    // Exceeding threshold breaks.
    assert_eq!(
        policy.should_retry(&flood_ctx(1, 31)),
        ControlFlow::Break(())
    );

    // Non-420 RPC error never retries.
    let bad_request = RetryContext {
        fail_count: NonZeroU32::MIN,
        slept_so_far: Duration::ZERO,
        error: InvocationError::Rpc(RpcError {
            code: 400,
            name: "PEER_ID_INVALID".to_string(),
            value: None,
            caused_by: None,
        }),
    };
    assert_eq!(policy.should_retry(&bad_request), ControlFlow::Break(()));

    // I/O errors ignore threshold and sleep `io_errors_as_flood_of` while within `tries`.
    assert_eq!(
        policy.should_retry(&io_ctx(1)),
        ControlFlow::Continue(Duration::from_secs(45))
    );
    assert_eq!(policy.should_retry(&io_ctx(3)), ControlFlow::Break(()));

    // When `io_errors_as_flood_of` is None, I/O errors break immediately.
    let no_io_retry = AutoSleep {
        io_errors_as_flood_of: None,
        ..AutoSleep::default()
    };
    assert_eq!(no_io_retry.should_retry(&io_ctx(1)), ControlFlow::Break(()));
}

#[test]
fn address_candidates_orders_ipv4_and_ipv6_with_fallback() {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

    let dc = DcOption {
        id: 2,
        ipv4: SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443),
        ipv6: SocketAddrV6::new(
            Ipv6Addr::new(0x2001, 0x67c, 0x4e8, 0xf002, 0, 0, 0, 0xa),
            443,
            0,
            0,
        ),
        auth_key: None,
    };
    assert_eq!(
        address_candidates(&dc, false, false),
        vec![SocketAddr::V4(dc.ipv4)]
    );
    assert_eq!(
        address_candidates(&dc, true, false),
        vec![SocketAddr::V6(dc.ipv6)]
    );
    assert_eq!(
        address_candidates(&dc, false, true),
        vec![SocketAddr::V4(dc.ipv4), SocketAddr::V6(dc.ipv6)]
    );
    assert_eq!(
        address_candidates(&dc, true, true),
        vec![SocketAddr::V6(dc.ipv6), SocketAddr::V4(dc.ipv4)]
    );
}
