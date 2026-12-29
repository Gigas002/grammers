use super::*;

const HEX_16: &str = "0102030405060708090a0b0c0d0e0f10";
const HEX_DD_17: &str = "dd0102030405060708090a0b0c0d0e0f10";

#[test]
fn secret_parse_supports_hex_and_base64_and_redacts_debug() {
    let raw = MtProxySecret::parse(HEX_16).unwrap();
    assert_eq!(raw.kind, SecretKind::Plain);
    assert_eq!(
        raw.key,
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    );
    let debug = format!("{raw:?}");
    assert!(debug.contains("[REDACTED]"));
    assert!(!debug.contains("16"));

    let padded = MtProxySecret::parse(HEX_DD_17).unwrap();
    assert_eq!(padded.kind, SecretKind::Padded);
    assert_eq!(padded.key, raw.key);

    // URL-safe base64 without padding for the same 17-byte dd secret.
    let mut b64_bytes = vec![0xdd];
    b64_bytes.extend_from_slice(&raw.key);
    let b64 = general_purpose::URL_SAFE_NO_PAD.encode(&b64_bytes);
    let parsed_b64 = MtProxySecret::parse(&b64).unwrap();
    assert_eq!(parsed_b64.kind, SecretKind::Padded);
    assert_eq!(parsed_b64.key, raw.key);

    // Standard base64 with padding for 16-byte secret.
    let std_b64 = general_purpose::STANDARD.encode(raw.key);
    let parsed_std = MtProxySecret::parse(&std_b64).unwrap();
    assert_eq!(parsed_std.kind, SecretKind::Plain);
    assert_eq!(parsed_std.key, raw.key);
}

#[test]
fn secret_parse_rejects_invalid_and_oversized_secrets() {
    for bad in [
        "",
        "abcd",
        "0102030405060708090a0b0c0d0e0f",       // 15 bytes
        "ee0102030405060708090a0b0c0d0e0f10",   // ee without a domain
        "dd0102030405060708090a0b0c0d0e0f1011", // dd with too much
        "aa0102030405060708090a0b0c0d0e0f10",   // 17 bytes without a known prefix
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",     // non-hex, wrong base64 length
    ] {
        assert_eq!(
            MtProxySecret::parse(bad).unwrap_err().kind(),
            ErrorKind::InvalidInput,
            "secret: {bad}"
        );
    }

    let longest = format!("ee{HEX_16}{}", "61".repeat(MAX_DOMAIN_LEN));
    assert!(MtProxySecret::parse(&longest).is_ok());
    for too_long in [format!("{longest}61"), "a".repeat(100_000)] {
        assert_eq!(
            MtProxySecret::parse(&too_long).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
    }
}

#[test]
fn secrets_can_have_the_domain_of_a_website() {
    let hex = format!("ee{HEX_16}6578616d706c652e636f6d");
    let mut bytes = vec![0xee];
    bytes.extend(1..=16);
    bytes.extend(b"example.com");
    let base64 = general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    for encoded in [&hex, &hex.to_uppercase(), &base64] {
        let secret = MtProxySecret::parse(encoded).unwrap();
        assert_eq!(secret.domain(), Some(&b"example.com"[..]));
        assert_eq!(secret.to_hex(), hex);
    }
    for hex in [HEX_16, HEX_DD_17] {
        let secret = MtProxySecret::parse(hex).unwrap();
        assert_eq!(secret.domain(), None);
        assert_eq!(secret.to_hex(), hex);
    }
}

#[test]
fn parse_url_accepts_all_supported_schemes() {
    assert!(is_mtproxy_url(&format!("mtproto://{HEX_16}@127.0.0.1:443")));
    assert!(is_mtproxy_url(&format!(
        "mtproxy://proxy.example.com:443?secret={HEX_DD_17}"
    )));
    assert!(is_mtproxy_url(&format!("mtp://{HEX_16}@[::1]:8443")));
    assert!(is_mtproxy_url(&format!(
        "tg://proxy?server=127.0.0.1&port=443&secret={HEX_16}"
    )));
    assert!(!is_mtproxy_url("socks5://127.0.0.1:1080"));
    assert!(!is_mtproxy_url("not a url"));

    let u1 = Url::parse(&format!("mtproto://{HEX_16}@127.0.0.1:443")).unwrap();
    let s1 = parse_url(&u1).unwrap();
    assert_eq!(s1.host, "127.0.0.1");
    assert_eq!(s1.port, 443);
    assert_eq!(s1.secret.kind, SecretKind::Plain);

    let u2 = Url::parse(&format!("mtp://{HEX_DD_17}@[::1]:8443")).unwrap();
    let s2 = parse_url(&u2).unwrap();
    assert_eq!(s2.host, "::1");
    assert_eq!(s2.port, 8443);
    assert_eq!(s2.secret.kind, SecretKind::Padded);

    let u3 = Url::parse(&format!(
        "tg://proxy?server=proxy.example.com&port=443&secret={HEX_16}"
    ))
    .unwrap();
    let s3 = parse_url(&u3).unwrap();
    assert_eq!(s3.host, "proxy.example.com");
    assert_eq!(s3.port, 443);
    assert_eq!(s3.secret.kind, SecretKind::Plain);
}

#[test]
fn parse_url_rejects_malformed_urls() {
    for bad in [
        format!("mtproto://{HEX_16}:pass@127.0.0.1:443"),
        format!("mtproto://{HEX_16}@127.0.0.1:443#frag"),
        format!("mtproto://{HEX_16}@127.0.0.1:0"),
        format!("mtproto://{HEX_16}@127.0.0.1"),
        "mtproto://127.0.0.1:443".to_string(),
        format!("mtproto://{HEX_16}@127.0.0.1:443?secret={HEX_16}"),
        format!("mtproto://{HEX_16}@127.0.0.1:443?extra=1"),
        format!("tg://resolve?server=127.0.0.1&port=443&secret={HEX_16}"),
        format!("tg://proxy?port=443&secret={HEX_16}"),
        format!("tg://proxy?server=127.0.0.1&port=0&secret={HEX_16}"),
        "tg://proxy?server=127.0.0.1&port=443".to_string(),
    ] {
        let url = Url::parse(&bad).unwrap();
        assert!(parse_url(&url).is_err(), "expected error for {bad}");
    }
}

#[test]
fn transport_for_proxy_validates_dc_id() {
    let url_raw = format!("mtproto://{HEX_16}@127.0.0.1:443");
    let url_padded = format!("mtproto://{HEX_DD_17}@127.0.0.1:443");

    assert!(transport_for_proxy(&url_raw, 2).is_ok());
    assert!(transport_for_proxy(&url_padded, -2).is_ok());
    assert_eq!(
        transport_for_proxy(&url_raw, 0).err().unwrap().kind(),
        ErrorKind::InvalidInput
    );
}
