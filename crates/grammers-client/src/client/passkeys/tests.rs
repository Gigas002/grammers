// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types as tl;

use super::{
    PasskeyInfo, PasskeyLoginCredential, PasskeyLoginMigration, PasskeyRegistrationCredential,
    build_finish_passkey_login_request, extract_data_json,
};

#[test]
fn passkey_info_decodes_all_fields() {
    let raw = tl::enums::Passkey::Passkey(tl::types::Passkey {
        id: "pk_123".to_owned(),
        name: "YubiKey 5".to_owned(),
        date: 1_700_000_000,
        software_emoji_id: Some(555_666),
        last_usage_date: Some(1_700_100_000),
    });

    let info = PasskeyInfo::from(raw);
    assert_eq!(info.id, "pk_123");
    assert_eq!(info.name, "YubiKey 5");
    assert_eq!(info.date, 1_700_000_000);
    assert_eq!(info.software_emoji_id, Some(555_666));
    assert_eq!(info.last_usage_date, Some(1_700_100_000));
}

#[test]
fn registration_credential_encodes_and_redacts_debug() {
    let cred = PasskeyRegistrationCredential {
        id: "cred-id".to_owned(),
        raw_id: "raw-id".to_owned(),
        client_data_json: r#"{"type":"webauthn.create"}"#.to_owned(),
        attestation_data: vec![0xDE, 0xAD, 0xBE, 0xEF],
    };

    let dbg = format!("{cred:?}");
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains("222"));

    let raw: tl::enums::InputPasskeyCredential = cred.into();
    let tl::enums::InputPasskeyCredential::PublicKey(pk) = raw;
    assert_eq!(pk.id, "cred-id");
    assert_eq!(pk.raw_id, "raw-id");
    match pk.response {
        tl::enums::InputPasskeyResponse::Register(r) => {
            assert_eq!(
                extract_data_json(r.client_data),
                r#"{"type":"webauthn.create"}"#
            );
            assert_eq!(r.attestation_data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        }
        other => panic!("expected Register response, got {other:?}"),
    }
}

#[test]
fn login_credential_encodes_with_migration_and_redacts_debug() {
    let cred = PasskeyLoginCredential {
        id: "login-id".to_owned(),
        raw_id: "login-raw".to_owned(),
        client_data_json: r#"{"type":"webauthn.get"}"#.to_owned(),
        authenticator_data: vec![1, 2, 3],
        signature: vec![9, 8, 7],
        user_handle: "user-42".to_owned(),
    };

    let dbg = format!("{cred:?}");
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains("[9, 8, 7]"));

    let req = build_finish_passkey_login_request(
        cred,
        Some(PasskeyLoginMigration {
            from_dc_id: 2,
            from_auth_key_id: 42_000,
        }),
    );
    assert_eq!(req.from_dc_id, Some(2));
    assert_eq!(req.from_auth_key_id, Some(42_000));
    let tl::enums::InputPasskeyCredential::PublicKey(pk) = req.credential;
    match pk.response {
        tl::enums::InputPasskeyResponse::Login(l) => {
            assert_eq!(
                extract_data_json(l.client_data),
                r#"{"type":"webauthn.get"}"#
            );
            assert_eq!(l.authenticator_data, vec![1, 2, 3]);
            assert_eq!(l.signature, vec![9, 8, 7]);
            assert_eq!(l.user_handle, "user-42");
        }
        other => panic!("expected Login response, got {other:?}"),
    }
}
