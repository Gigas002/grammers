use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};

use super::*;

#[test]
fn percent_decode_handles_valid_and_invalid_sequences() {
    assert_eq!(percent_decode("alice").unwrap(), "alice");
    assert_eq!(
        percent_decode("hello%20world%3A42%40").unwrap(),
        "hello world:42@"
    );
    assert_eq!(percent_decode("test%C3%A9").unwrap(), "testé");

    for bad in ["%", "%2", "abc%2", "%ZZ", "%2G", "%FF"] {
        let err = percent_decode(bad).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "input: {bad}");
    }
}

#[test]
fn build_request_formats_unauthenticated_and_authenticated() {
    let v4 = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(149, 154, 167, 51), 443));
    let req = build_request(&v4, None, None).unwrap();
    assert_eq!(
        req,
        "CONNECT 149.154.167.51:443 HTTP/1.1\r\nHost: 149.154.167.51:443\r\n\r\n"
    );

    let auth_req = build_request(&v4, Some("user"), Some("pass")).unwrap();
    assert_eq!(
        auth_req,
        "CONNECT 149.154.167.51:443 HTTP/1.1\r\nHost: 149.154.167.51:443\r\nProxy-Authorization: Basic dXNlcjpwYXNz\r\n\r\n"
    );

    let v6 = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 0));
    let v6_req = build_request(&v6, None, None).unwrap();
    assert!(v6_req.starts_with("CONNECT [::1]:443 HTTP/1.1\r\n"));
}

#[test]
fn build_request_rejects_invalid_credentials_and_scoped_ipv6() {
    let v4 = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 443));

    assert_eq!(
        build_request(&v4, Some("bad:user"), Some("pass"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        build_request(&v4, Some("user\r\n"), Some("pass"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        build_request(&v4, Some("user"), Some("pa\0ss"))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );

    let scoped_v6 = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 443, 0, 2));
    assert_eq!(
        build_request(&scoped_v6, None, None).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn parse_response_handles_status_codes_and_malformed_headers() {
    assert!(parse_response(b"HTTP/1.1 200 Connection Established\r\n\r\n").unwrap());
    assert!(parse_response(b"HTTP/1.0 200 OK\r\n\r\n").unwrap());
    assert!(!parse_response(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap());

    assert_eq!(
        parse_response(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")
            .unwrap_err()
            .kind(),
        ErrorKind::ConnectionRefused
    );
    assert_eq!(
        parse_response(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    assert_eq!(
        parse_response(b"HTTP/1.1 502 Bad Gateway\r\n\r\n")
            .unwrap_err()
            .kind(),
        ErrorKind::ConnectionRefused
    );

    for bad in [
        b"".as_slice(),
        b"HTTP/2 200 OK\r\n\r\n",
        b"HTTP/1.1 abc OK\r\n\r\n",
        &[0xff, 0xfe, 0x0d, 0x0a],
    ] {
        assert_eq!(
            parse_response(bad).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
}
