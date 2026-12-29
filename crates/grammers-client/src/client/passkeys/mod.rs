// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in WebAuthn passkey authentication and account management wrappers
//! (`auth.initPasskeyLogin`, `auth.finishPasskeyLogin`,
//! `account.initPasskeyRegistration`, `account.registerPasskey`,
//! `account.getPasskeys`, `account.deletePasskey`).

#![cfg(feature = "passkeys")]

use std::fmt;

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

use super::Client;
use super::auth::SignInError;
use crate::peer::User;

/// A registered Telegram WebAuthn passkey entry (`Passkey`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyInfo {
    /// Server-assigned passkey identifier.
    pub id: String,
    /// Human-readable authenticator or device name.
    pub name: String,
    /// Unix timestamp when the passkey was created.
    pub date: i32,
    /// Optional custom emoji document ID representing the authenticator software.
    pub software_emoji_id: Option<i64>,
    /// Unix timestamp of the most recent sign-in using this passkey, if any.
    pub last_usage_date: Option<i32>,
}

impl From<tl::enums::Passkey> for PasskeyInfo {
    fn from(raw: tl::enums::Passkey) -> Self {
        match raw {
            tl::enums::Passkey::Passkey(p) => Self {
                id: p.id,
                name: p.name,
                date: p.date,
                software_emoji_id: p.software_emoji_id,
                last_usage_date: p.last_usage_date,
            },
        }
    }
}

/// WebAuthn registration credential produced by the platform authenticator
/// in response to [`Client::init_passkey_registration`].
#[derive(Clone, PartialEq, Eq)]
pub struct PasskeyRegistrationCredential {
    /// Credential ID (base64url).
    pub id: String,
    /// Raw credential ID string expected by Telegram.
    pub raw_id: String,
    /// Serialized WebAuthn `clientDataJSON`.
    pub client_data_json: String,
    /// CBOR-encoded WebAuthn attestation object bytes.
    pub attestation_data: Vec<u8>,
}

impl fmt::Debug for PasskeyRegistrationCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeyRegistrationCredential")
            .field("id", &self.id)
            .field("raw_id", &self.raw_id)
            .field("client_data_json_len", &self.client_data_json.len())
            .field("attestation_data", &"<redacted>")
            .finish()
    }
}

impl From<PasskeyRegistrationCredential> for tl::enums::InputPasskeyCredential {
    fn from(cred: PasskeyRegistrationCredential) -> Self {
        tl::types::InputPasskeyCredentialPublicKey {
            id: cred.id,
            raw_id: cred.raw_id,
            response: tl::types::InputPasskeyResponseRegister {
                client_data: tl::types::DataJson {
                    data: cred.client_data_json,
                }
                .into(),
                attestation_data: cred.attestation_data,
            }
            .into(),
        }
        .into()
    }
}

/// WebAuthn login assertion produced by the platform authenticator
/// in response to [`Client::init_passkey_login`].
#[derive(Clone, PartialEq, Eq)]
pub struct PasskeyLoginCredential {
    /// Credential ID (base64url).
    pub id: String,
    /// Raw credential ID string expected by Telegram.
    pub raw_id: String,
    /// Serialized WebAuthn `clientDataJSON`.
    pub client_data_json: String,
    /// Raw WebAuthn `authenticatorData` bytes.
    pub authenticator_data: Vec<u8>,
    /// Raw WebAuthn assertion signature bytes.
    pub signature: Vec<u8>,
    /// WebAuthn `userHandle` returned by the authenticator.
    pub user_handle: String,
}

impl fmt::Debug for PasskeyLoginCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeyLoginCredential")
            .field("id", &self.id)
            .field("raw_id", &self.raw_id)
            .field("client_data_json_len", &self.client_data_json.len())
            .field("authenticator_data_len", &self.authenticator_data.len())
            .field("signature", &"<redacted>")
            .field("user_handle", &self.user_handle)
            .finish()
    }
}

impl From<PasskeyLoginCredential> for tl::enums::InputPasskeyCredential {
    fn from(cred: PasskeyLoginCredential) -> Self {
        tl::types::InputPasskeyCredentialPublicKey {
            id: cred.id,
            raw_id: cred.raw_id,
            response: tl::types::InputPasskeyResponseLogin {
                client_data: tl::types::DataJson {
                    data: cred.client_data_json,
                }
                .into(),
                authenticator_data: cred.authenticator_data,
                signature: cred.signature,
                user_handle: cred.user_handle,
            }
            .into(),
        }
        .into()
    }
}

/// Optional source-DC metadata passed to `auth.finishPasskeyLogin` when migrating
/// a passkey login from another datacenter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasskeyLoginMigration {
    /// Source datacenter ID where the login was initiated.
    pub from_dc_id: i32,
    /// Source authorization key ID on `from_dc_id`.
    pub from_auth_key_id: i64,
}

pub(crate) fn build_finish_passkey_login_request(
    credential: PasskeyLoginCredential,
    migration: Option<PasskeyLoginMigration>,
) -> tl::functions::auth::FinishPasskeyLogin {
    tl::functions::auth::FinishPasskeyLogin {
        credential: credential.into(),
        from_dc_id: migration.map(|m| m.from_dc_id),
        from_auth_key_id: migration.map(|m| m.from_auth_key_id),
    }
}

pub(crate) fn extract_data_json(raw: tl::enums::DataJson) -> String {
    match raw {
        tl::enums::DataJson::Json(j) => j.data,
    }
}

impl Client {
    /// Start a WebAuthn passkey login flow and return the server's challenge `DataJSON` string.
    pub async fn init_passkey_login(&self, api_hash: &str) -> Result<String, InvocationError> {
        let raw = self
            .invoke(&tl::functions::auth::InitPasskeyLogin {
                api_id: self.0.api_id,
                api_hash: api_hash.to_owned(),
            })
            .await?;
        let tl::enums::auth::PasskeyLoginOptions::Options(opts) = raw;
        Ok(extract_data_json(opts.options))
    }

    /// Complete a WebAuthn passkey login with the platform authenticator's assertion.
    pub async fn finish_passkey_login(
        &self,
        credential: PasskeyLoginCredential,
        migration: Option<PasskeyLoginMigration>,
    ) -> Result<User, SignInError> {
        let request = build_finish_passkey_login_request(credential, migration);
        match self.invoke(&request).await {
            Ok(tl::enums::auth::Authorization::Authorization(auth)) => {
                self.complete_login(auth).await.map_err(SignInError::Other)
            }
            Ok(tl::enums::auth::Authorization::SignUpRequired(required)) => {
                Err(SignInError::sign_up(required))
            }
            Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                let token = self
                    .get_password_information()
                    .await
                    .map_err(SignInError::Other)?;
                Err(SignInError::PasswordRequired(token))
            }
            Err(err) => Err(SignInError::Other(err)),
        }
    }

    /// Request WebAuthn passkey registration options (`DataJSON`) for the signed-in account.
    pub async fn init_passkey_registration(&self) -> Result<String, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::InitPasskeyRegistration {})
            .await?;
        let tl::enums::account::PasskeyRegistrationOptions::Options(opts) = raw;
        Ok(extract_data_json(opts.options))
    }

    /// Register a newly created WebAuthn passkey on the signed-in account.
    pub async fn register_passkey(
        &self,
        credential: PasskeyRegistrationCredential,
    ) -> Result<PasskeyInfo, InvocationError> {
        let raw = self
            .invoke(&tl::functions::account::RegisterPasskey {
                credential: credential.into(),
            })
            .await?;
        Ok(PasskeyInfo::from(raw))
    }

    /// List all passkeys registered on the signed-in account.
    pub async fn get_passkeys(&self) -> Result<Vec<PasskeyInfo>, InvocationError> {
        let raw = self.invoke(&tl::functions::account::GetPasskeys {}).await?;
        let tl::enums::account::Passkeys::Passkeys(list) = raw;
        Ok(list.passkeys.into_iter().map(PasskeyInfo::from).collect())
    }

    /// Remove a registered passkey by its `id`.
    pub async fn delete_passkey(&self, id: impl Into<String>) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::account::DeletePasskey { id: id.into() })
            .await
    }
}

#[cfg(test)]
mod tests;
