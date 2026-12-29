// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Extended authentication helpers: QR login tokens, email verification, signing up,
//! login code resend, and nearest-DC discovery.

#![cfg(feature = "auth-extended")]

use std::time::Duration;

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

use super::Client;
use super::auth::{LoginToken, PasswordToken, SignInError};
use crate::peer::User;
use crate::utils::encode_base64url;

const QR_URL_PREFIX: &str = "tg://login?token=";

/// A QR-code login token returned by Telegram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrLoginToken {
    /// Raw opaque login token bytes.
    pub token: Vec<u8>,
    /// Unix timestamp (seconds) when this token expires.
    pub expires_at: i32,
}

impl QrLoginToken {
    /// Encode this token as a Telegram QR login URL (`tg://login?token=<base64url>`).
    pub fn login_url(&self) -> String {
        format!("{QR_URL_PREFIX}{}", encode_base64url(&self.token))
    }

    /// Parse raw token bytes out of a `tg://login?token=...` URL.
    pub fn parse_login_url(url: &str) -> Option<Vec<u8>> {
        let encoded = url.strip_prefix(QR_URL_PREFIX)?;
        decode_base64url(encoded)
    }

    /// Remaining lifetime relative to `now_unix` seconds, clamped to zero when expired.
    pub fn remaining_ttl(&self, now_unix: i32) -> Duration {
        let secs = i64::from(self.expires_at).saturating_sub(i64::from(now_unix));
        if secs <= 0 {
            Duration::ZERO
        } else {
            Duration::from_secs(secs as u64)
        }
    }

    /// Returns `true` if the token has expired at `now_unix`.
    pub fn is_expired(&self, now_unix: i32) -> bool {
        now_unix >= self.expires_at
    }
}

/// Outcome of a QR login export/import step.
pub enum QrLoginState {
    /// Display this token as a QR code and wait for confirmation (or re-export before expiry).
    Token(QrLoginToken),
    /// Telegram requires migrating to `dc_id` and calling [`Client::import_login_token`].
    MigrateTo { dc_id: i32, token: Vec<u8> },
    /// QR login succeeded and the user is now authorized.
    Authorized(Box<User>),
    /// QR login was confirmed, but the account requires a 2FA cloud password.
    PasswordRequired(PasswordToken),
}

/// Purpose for an email verification flow.
#[derive(Clone, Debug, PartialEq)]
pub enum EmailVerifyPurpose {
    /// Adding the email address that Telegram requires before it sends the login code. It does if
    /// the type in [`LoginToken::raw`] is `SetUpEmailRequired`.
    LoginSetup(LoginToken),
    /// Changing the account's login email.
    LoginChange,
    /// Telegram Passport email verification.
    Passport,
}

impl From<EmailVerifyPurpose> for tl::enums::EmailVerifyPurpose {
    fn from(purpose: EmailVerifyPurpose) -> Self {
        match purpose {
            EmailVerifyPurpose::LoginSetup(token) => tl::types::EmailVerifyPurposeLoginSetup {
                phone_number: token.phone,
                phone_code_hash: token.raw.phone_code_hash,
            }
            .into(),
            EmailVerifyPurpose::LoginChange => tl::enums::EmailVerifyPurpose::LoginChange,
            EmailVerifyPurpose::Passport => tl::enums::EmailVerifyPurpose::Passport,
        }
    }
}

/// Metadata about a verification code sent to an email address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentEmailCodeInfo {
    pub email_pattern: String,
    pub length: i32,
}

impl From<tl::enums::account::SentEmailCode> for SentEmailCodeInfo {
    fn from(raw: tl::enums::account::SentEmailCode) -> Self {
        match raw {
            tl::enums::account::SentEmailCode::Code(c) => Self {
                email_pattern: c.email_pattern,
                length: c.length,
            },
        }
    }
}

/// Result of verifying an email code.
#[derive(Clone, Debug, PartialEq)]
pub enum EmailVerifyResult {
    /// Email verified without triggering a login code.
    Verified { email: String },
    /// Email verified during login setup, which continues with [`Client::sign_in`] and the token of
    /// the login code that was sent now, if there's one.
    VerifiedLogin {
        email: String,
        token: Option<LoginToken>,
    },
}

impl EmailVerifyResult {
    /// The phone number is only needed if the purpose was [`EmailVerifyPurpose::LoginSetup`].
    fn from_raw(raw: tl::enums::account::EmailVerified, phone: String) -> Self {
        match raw {
            tl::enums::account::EmailVerified::Verified(v) => Self::Verified { email: v.email },
            tl::enums::account::EmailVerified::Login(v) => {
                let token = match v.sent_code {
                    tl::enums::auth::SentCode::Code(raw) => Some(LoginToken { phone, raw }),
                    tl::enums::auth::SentCode::Success(_)
                    | tl::enums::auth::SentCode::PaymentRequired(_) => None,
                };
                Self::VerifiedLogin {
                    email: v.email,
                    token,
                }
            }
        }
    }
}

/// Nearest datacenter info returned by `help.getNearestDc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NearestDcInfo {
    pub country: String,
    pub this_dc: i32,
    pub nearest_dc: i32,
}

impl From<tl::enums::NearestDc> for NearestDcInfo {
    fn from(raw: tl::enums::NearestDc) -> Self {
        match raw {
            tl::enums::NearestDc::Dc(dc) => Self {
                country: dc.country,
                this_dc: dc.this_dc,
                nearest_dc: dc.nearest_dc,
            },
        }
    }
}

impl Client {
    /// Export a QR login token (`auth.exportLoginToken`).
    ///
    /// Automatically handles `SESSION_PASSWORD_NEEDED` by returning
    /// [`QrLoginState::PasswordRequired`]. When Telegram responds with
    /// [`QrLoginState::MigrateTo`], call [`Client::import_login_token`] to follow the migration.
    pub async fn export_login_token(
        &self,
        api_hash: &str,
        except_ids: &[i64],
    ) -> Result<QrLoginState, SignInError> {
        let request = tl::functions::auth::ExportLoginToken {
            api_id: self.0.api_id,
            api_hash: api_hash.to_string(),
            except_ids: except_ids.to_vec(),
        };

        let result = match self.invoke(&request).await {
            Ok(tok) => tok,
            Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                let token = self
                    .get_password_information()
                    .await
                    .map_err(SignInError::Other)?;
                return Ok(QrLoginState::PasswordRequired(token));
            }
            Err(err) => return Err(SignInError::Other(err)),
        };

        self.handle_qr_login_response(result).await
    }

    /// Migrate the home DC to `dc_id` and import the QR login token (`auth.importLoginToken`).
    pub async fn import_login_token(
        &self,
        dc_id: i32,
        token: &[u8],
    ) -> Result<QrLoginState, SignInError> {
        let old_dc_id = self
            .0
            .session
            .home_dc_id()
            .map_err(|e| SignInError::Other(e.into()))?;
        if old_dc_id != dc_id {
            self.0.handle.disconnect_from_dc(old_dc_id);
            self.0
                .session
                .set_home_dc_id(dc_id)
                .await
                .map_err(|e| SignInError::Other(e.into()))?;
        }

        let request = tl::functions::auth::ImportLoginToken {
            token: token.to_vec(),
        };

        let result = match self.invoke(&request).await {
            Ok(tok) => tok,
            Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                let token = self
                    .get_password_information()
                    .await
                    .map_err(SignInError::Other)?;
                return Ok(QrLoginState::PasswordRequired(token));
            }
            Err(err) => return Err(SignInError::Other(err)),
        };

        self.handle_qr_login_response(result).await
    }

    /// Export a QR login token and automatically follow a DC migration if Telegram requests one.
    pub async fn export_login_token_auto_migrate(
        &self,
        api_hash: &str,
        except_ids: &[i64],
    ) -> Result<QrLoginState, SignInError> {
        match self.export_login_token(api_hash, except_ids).await? {
            QrLoginState::MigrateTo { dc_id, token } => {
                self.import_login_token(dc_id, &token).await
            }
            other => Ok(other),
        }
    }

    /// Accept a QR login token scanned by an already-authorized client (`auth.acceptLoginToken`).
    pub async fn accept_login_token(
        &self,
        token: &[u8],
    ) -> Result<tl::enums::Authorization, InvocationError> {
        self.invoke(&tl::functions::auth::AcceptLoginToken {
            token: token.to_vec(),
        })
        .await
    }

    /// Re-send the authentication code for an in-progress login (`auth.resendCode`).
    pub async fn resend_login_code(
        &self,
        token: &LoginToken,
        reason: Option<String>,
    ) -> Result<LoginToken, InvocationError> {
        let sent = self
            .invoke(&tl::functions::auth::ResendCode {
                phone_number: token.phone.clone(),
                phone_code_hash: token.raw.phone_code_hash.clone(),
                reason,
            })
            .await?;

        let raw = match sent {
            tl::enums::auth::SentCode::Code(code) => code,
            tl::enums::auth::SentCode::Success(_)
            | tl::enums::auth::SentCode::PaymentRequired(_) => token.raw.clone(),
        };

        Ok(LoginToken {
            phone: token.phone.clone(),
            raw,
        })
    }

    /// Create an account, after [`Client::sign_in`] fails with [`SignInError::SignUpRequired`].
    ///
    /// This accepts the terms in the error, which have to be shown before. The last name can be
    /// empty. People who have this phone number in their contacts are told about it if
    /// `notify_contacts` is true.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(client: grammers_client::Client, token: grammers_client::client::LoginToken) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::SignInError;
    ///
    /// match client.sign_in(&token, "12345").await {
    ///     Err(SignInError::SignUpRequired(terms)) => {
    ///         if let Some(terms) = terms {
    ///             println!("By continuing, you accept: {}", terms.text);
    ///         }
    ///         client.sign_up(&token, "Alice", "", true).await?;
    ///     }
    ///     result => drop(result?),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the request fails, for example because the code of this token wasn't correct, or because
    /// Telegram doesn't let this application create accounts.
    pub async fn sign_up(
        &self,
        token: &LoginToken,
        first_name: &str,
        last_name: &str,
        notify_contacts: bool,
    ) -> Result<User, SignInError> {
        let authorization = self
            .invoke(&tl::functions::auth::SignUp {
                no_joined_notifications: !notify_contacts,
                phone_number: token.phone.clone(),
                phone_code_hash: token.raw.phone_code_hash.clone(),
                first_name: first_name.to_owned(),
                last_name: last_name.to_owned(),
            })
            .await
            .map_err(SignInError::Other)?;
        match authorization {
            tl::enums::auth::Authorization::Authorization(authorization) => self
                .complete_login(authorization)
                .await
                .map_err(SignInError::Other),
            tl::enums::auth::Authorization::SignUpRequired(required) => {
                Err(SignInError::sign_up(required))
            }
        }
    }

    /// Fetch the new terms of service, if they changed and have to be accepted.
    ///
    /// Whoever declines them has to delete the account. The returned time is when to ask again
    /// whether there are new ones, in seconds since the Unix epoch.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn new_terms_of_service(
        &self,
    ) -> Result<(Option<tl::types::help::TermsOfService>, i32), InvocationError> {
        Ok(
            match self
                .invoke(&tl::functions::help::GetTermsOfServiceUpdate {})
                .await?
            {
                tl::enums::help::TermsOfServiceUpdate::Empty(update) => (None, update.expires),
                tl::enums::help::TermsOfServiceUpdate::Update(update) => {
                    let tl::enums::help::TermsOfService::Service(terms) = update.terms_of_service;
                    (Some(terms), update.expires)
                }
            },
        )
    }

    /// Accept the terms from [`Client::new_terms_of_service`].
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn accept_terms_of_service(
        &self,
        terms: &tl::types::help::TermsOfService,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::help::AcceptTermsOfService {
            id: terms.id.clone(),
        })
        .await
        .map(drop)
    }

    /// Send an email verification code (`account.sendVerifyEmailCode`).
    pub async fn send_verify_email_code(
        &self,
        purpose: EmailVerifyPurpose,
        email: &str,
    ) -> Result<SentEmailCodeInfo, InvocationError> {
        let sent = self
            .invoke(&tl::functions::account::SendVerifyEmailCode {
                purpose: purpose.into(),
                email: email.to_string(),
            })
            .await?;
        Ok(sent.into())
    }

    /// Verify an email address using a received code (`account.verifyEmail`).
    pub async fn verify_email_code(
        &self,
        purpose: EmailVerifyPurpose,
        code: &str,
    ) -> Result<EmailVerifyResult, InvocationError> {
        let phone = match &purpose {
            EmailVerifyPurpose::LoginSetup(token) => token.phone.clone(),
            EmailVerifyPurpose::LoginChange | EmailVerifyPurpose::Passport => String::new(),
        };
        let verified = self
            .invoke(&tl::functions::account::VerifyEmail {
                purpose: purpose.into(),
                verification: tl::types::EmailVerificationCode {
                    code: code.to_string(),
                }
                .into(),
            })
            .await?;
        Ok(EmailVerifyResult::from_raw(verified, phone))
    }

    /// Query the nearest Telegram datacenter (`help.getNearestDc`).
    pub async fn nearest_dc(&self) -> Result<NearestDcInfo, InvocationError> {
        let raw = self.invoke(&tl::functions::help::GetNearestDc {}).await?;
        Ok(raw.into())
    }

    async fn handle_qr_login_response(
        &self,
        raw: tl::enums::auth::LoginToken,
    ) -> Result<QrLoginState, SignInError> {
        match raw {
            tl::enums::auth::LoginToken::Token(tok) => Ok(QrLoginState::Token(QrLoginToken {
                token: tok.token,
                expires_at: tok.expires,
            })),
            tl::enums::auth::LoginToken::MigrateTo(mig) => Ok(QrLoginState::MigrateTo {
                dc_id: mig.dc_id,
                token: mig.token,
            }),
            tl::enums::auth::LoginToken::Success(ok) => match ok.authorization {
                tl::enums::auth::Authorization::Authorization(auth) => {
                    let user = self
                        .complete_login(auth)
                        .await
                        .map_err(SignInError::Other)?;
                    Ok(QrLoginState::Authorized(Box::new(user)))
                }
                tl::enums::auth::Authorization::SignUpRequired(required) => {
                    Err(SignInError::sign_up(required))
                }
            },
        }
    }
}

pub(crate) fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let trimmed = input.trim_end_matches('=');
    if trimmed.len() % 4 == 1 {
        return None;
    }

    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;

    for byte in trimmed.bytes() {
        let val = match byte {
            b'A'..=b'Z' => (byte - b'A') as u32,
            b'a'..=b'z' => (byte - b'a' + 26) as u32,
            b'0'..=b'9' => (byte - b'0' + 52) as u32,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
