use std::sync::{Arc, Mutex};
use std::time::Duration;

use grammers_session::types::PeerId;
use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server::{self, SELF_ID, raw};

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
fn email_and_nearest_dc_conversions() {
    let sent = SentEmailCodeInfo::from(tl::enums::account::SentEmailCode::Code(
        tl::types::account::SentEmailCode {
            email_pattern: "a***@example.com".into(),
            length: 6,
        },
    ));
    assert_eq!(sent.email_pattern, "a***@example.com");
    assert_eq!(sent.length, 6);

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

fn sent_code(
    r#type: impl Into<tl::enums::auth::SentCodeType>,
    hash: &str,
) -> tl::enums::auth::SentCode {
    tl::types::auth::SentCode {
        r#type: r#type.into(),
        phone_code_hash: hash.to_owned(),
        next_type: None,
        timeout: None,
    }
    .into()
}

#[tokio::test]
async fn an_email_can_be_added_when_it_is_needed_to_sign_in() {
    let purpose = tl::enums::EmailVerifyPurpose::from(tl::types::EmailVerifyPurposeLoginSetup {
        phone_number: "+123".to_owned(),
        phone_code_hash: "first".to_owned(),
    });
    let client = test_server::client(move |_, request| {
        if tl::functions::auth::SendCode::from_boxed_bytes(request).is_ok() {
            let required = tl::types::auth::SentCodeTypeSetUpEmailRequired {
                apple_signin_allowed: false,
                google_signin_allowed: false,
            };
            return Ok(sent_code(required, "first").to_bytes());
        }
        if let Ok(request) = tl::functions::account::SendVerifyEmailCode::from_boxed_bytes(request)
        {
            assert_eq!(request.purpose, purpose);
            assert_eq!(request.email, "alice@example.com");
            let sent = tl::types::account::SentEmailCode {
                email_pattern: "a***@example.com".to_owned(),
                length: 6,
            };
            return Ok(tl::enums::account::SentEmailCode::from(sent).to_bytes());
        }
        if let Ok(request) = tl::functions::account::VerifyEmail::from_boxed_bytes(request) {
            assert_eq!(request.purpose, purpose);
            let app = tl::types::auth::SentCodeTypeApp { length: 5 };
            let verified = tl::types::account::EmailVerifiedLogin {
                email: "alice@example.com".to_owned(),
                sent_code: sent_code(app, "second"),
            };
            return Ok(tl::enums::account::EmailVerified::from(verified).to_bytes());
        }
        // The code that was sent after adding the email is used with its own hash.
        let request = tl::functions::auth::SignIn::from_boxed_bytes(request).unwrap();
        assert_eq!(request.phone_number, "+123");
        assert_eq!(request.phone_code_hash, "second");
        assert_eq!(request.phone_code.as_deref(), Some("456"));
        Err((400, "PHONE_CODE_INVALID"))
    })
    .await;

    let token = client.request_login_code("+123", "").await.unwrap();
    let purpose = EmailVerifyPurpose::LoginSetup(token);
    client
        .send_verify_email_code(purpose.clone(), "alice@example.com")
        .await
        .unwrap();
    let verified = client.verify_email_code(purpose, "123").await.unwrap();
    let EmailVerifyResult::VerifiedLogin {
        email,
        token: Some(token),
    } = verified
    else {
        panic!("no code was sent");
    };
    assert_eq!(email, "alice@example.com");
    assert!(matches!(
        client.sign_in(&token, "456").await,
        Err(SignInError::InvalidCode)
    ));
}

#[tokio::test]
async fn accounts_are_created_after_the_code() {
    let terms = |id: &str| tl::types::help::TermsOfService {
        popup: true,
        id: tl::types::DataJson {
            data: id.to_owned(),
        }
        .into(),
        text: "Be nice".to_owned(),
        entities: Vec::new(),
        min_age_confirm: Some(16),
    };
    let accepted = Arc::new(Mutex::new(false));
    let is_accepted = Arc::clone(&accepted);
    let client = test_server::client(move |_, request| {
        use tl::enums::auth::Authorization;

        if tl::functions::auth::SendCode::from_boxed_bytes(request).is_ok() {
            let app = tl::types::auth::SentCodeTypeApp { length: 5 };
            Ok(sent_code(app, "hash").to_bytes())
        } else if tl::functions::auth::SignIn::from_boxed_bytes(request).is_ok() {
            let required = tl::types::auth::AuthorizationSignUpRequired {
                terms_of_service: Some(terms("1").into()),
            };
            Ok(Authorization::from(required).to_bytes())
        } else if let Ok(request) = tl::functions::auth::SignUp::from_boxed_bytes(request) {
            assert_eq!(request.phone_number, "+123");
            assert_eq!(request.phone_code_hash, "hash");
            assert_eq!((&*request.first_name, &*request.last_name), ("Alice", ""));
            assert!(request.no_joined_notifications);
            let authorization = tl::types::auth::Authorization {
                setup_password_required: false,
                otherwise_relogin_days: None,
                tmp_sessions: None,
                future_auth_token: None,
                user: raw::user(SELF_ID),
            };
            Ok(Authorization::from(authorization).to_bytes())
        } else if let Ok(request) =
            tl::functions::help::AcceptTermsOfService::from_boxed_bytes(request)
        {
            assert_eq!(request.id, terms("2").id);
            *is_accepted.lock().unwrap() = true;
            Ok(true.to_bytes())
        } else if tl::functions::help::GetTermsOfServiceUpdate::from_boxed_bytes(request).is_ok() {
            let expires = 100;
            let update: tl::enums::help::TermsOfServiceUpdate = if *is_accepted.lock().unwrap() {
                tl::types::help::TermsOfServiceUpdateEmpty { expires }.into()
            } else {
                let terms_of_service = terms("2").into();
                tl::types::help::TermsOfServiceUpdate {
                    expires,
                    terms_of_service,
                }
                .into()
            };
            Ok(update.to_bytes())
        } else {
            // What else is needed after signing in.
            Err((400, "UNEXPECTED"))
        }
    })
    .await;

    let token = client.request_login_code("+123", "").await.unwrap();
    let Err(SignInError::SignUpRequired(Some(terms))) = client.sign_in(&token, "12345").await
    else {
        panic!("there should be no account yet");
    };
    assert_eq!(terms.text, "Be nice");
    let user = client.sign_up(&token, "Alice", "", false).await.unwrap();
    assert_eq!(user.id(), PeerId::user_unchecked(SELF_ID));

    // They changed later.
    let (terms, _) = client.new_terms_of_service().await.unwrap();
    client
        .accept_terms_of_service(&terms.unwrap())
        .await
        .unwrap();
    assert!(*accepted.lock().unwrap());
    assert_eq!(client.new_terms_of_service().await.unwrap(), (None, 100));
}
