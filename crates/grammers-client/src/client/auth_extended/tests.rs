use std::time::Duration;

use super::*;

#[test]
fn qr_login_url_roundtrip_and_padding_lengths() {
    for raw in [
        vec![],
        vec![0x01],
        vec![0x01, 0x02],
        vec![0x01, 0x02, 0x03],
        vec![0xff, 0xfe, 0xfd, 0x00, 0xab, 0xcd, 0xef],
    ] {
        let tok = QrLoginToken {
            token: raw.clone(),
            expires_at: 1_700_000_300,
        };
        let url = tok.login_url();
        let encoded = url.strip_prefix("tg://login?token=").unwrap();
        assert!(!encoded.contains('+'));
        assert!(!encoded.contains('/'));
        assert!(!encoded.contains('='));
        assert_eq!(QrLoginToken::parse_login_url(&url), Some(raw));
    }

    assert_eq!(QrLoginToken::parse_login_url("https://example.com"), None);
    assert_eq!(QrLoginToken::parse_login_url("tg://login?token=***"), None);
    assert_eq!(QrLoginToken::parse_login_url("tg://login?token=a"), None);
}

#[test]
fn qr_login_token_ttl_and_expiry() {
    let tok = QrLoginToken {
        token: vec![1, 2, 3],
        expires_at: 1000,
    };
    assert!(!tok.is_expired(999));
    assert_eq!(tok.remaining_ttl(700), Duration::from_secs(300));
    assert!(tok.is_expired(1000));
    assert_eq!(tok.remaining_ttl(1000), Duration::ZERO);
    assert_eq!(tok.remaining_ttl(1500), Duration::ZERO);
}

#[test]
fn email_verify_and_nearest_dc_conversions() {
    let tl_purpose: tl::enums::EmailVerifyPurpose = EmailVerifyPurpose::LoginSetup {
        phone_number: "+15551234567".into(),
        phone_code_hash: "hash123".into(),
    }
    .into();
    assert!(matches!(
        tl_purpose,
        tl::enums::EmailVerifyPurpose::LoginSetup(p)
        if p.phone_number == "+15551234567" && p.phone_code_hash == "hash123"
    ));

    let sent = SentEmailCodeInfo::from(tl::enums::account::SentEmailCode::Code(
        tl::types::account::SentEmailCode {
            email_pattern: "a***@example.com".into(),
            length: 6,
        },
    ));
    assert_eq!(sent.email_pattern, "a***@example.com");
    assert_eq!(sent.length, 6);

    let verified = EmailVerifyResult::from(tl::enums::account::EmailVerified::Verified(
        tl::types::account::EmailVerified {
            email: "alice@example.com".into(),
        },
    ));
    assert_eq!(
        verified,
        EmailVerifyResult::Verified {
            email: "alice@example.com".into(),
        }
    );

    let dc = NearestDcInfo::from(tl::enums::NearestDc::Dc(tl::types::NearestDc {
        country: "US".into(),
        this_dc: 2,
        nearest_dc: 1,
    }));
    assert_eq!(
        dc,
        NearestDcInfo {
            country: "US".into(),
            this_dc: 2,
            nearest_dc: 1,
        }
    );
}
