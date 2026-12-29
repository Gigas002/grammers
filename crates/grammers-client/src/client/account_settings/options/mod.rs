// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Settings that TDLib has as options.

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

use crate::Client;

#[cfg(test)]
mod tests;

/// Whether sensitive content is shown, from [`Client::sensitive_content`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensitiveContent {
    /// Whether you see it, instead of having to confirm it each time.
    pub is_shown: bool,
    /// Whether you can change it, which isn't possible in some countries.
    pub can_change: bool,
}

impl Client {
    /// Tells other people that you are online, or that you aren't anymore.
    ///
    /// You are offline again after a few minutes, so an application which is being used has to tell
    /// it every now and then.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn set_online(&self, online: bool) -> Result<(), InvocationError> {
        let offline = !online;
        self.invoke(&tl::functions::account::UpdateStatus { offline })
            .await
            .map(drop)
    }

    /// Fetches whether content that isn't for everyone is shown to you.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn sensitive_content(&self) -> Result<SensitiveContent, InvocationError> {
        let tl::enums::account::ContentSettings::Settings(settings) = self
            .invoke(&tl::functions::account::GetContentSettings {})
            .await?;
        Ok(SensitiveContent {
            is_shown: settings.sensitive_enabled,
            can_change: settings.sensitive_can_change,
        })
    }

    /// Changes whether content that isn't for everyone is shown to you.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because [`SensitiveContent::can_change`] is false.
    pub async fn show_sensitive_content(&self, show: bool) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::account::SetContentSettings {
            sensitive_enabled: show,
        })
        .await
        .map(drop)
    }

    /// Fetches whether you are notified when one of your contacts joins Telegram.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn is_notified_of_new_contacts(&self) -> Result<bool, InvocationError> {
        let silent = self
            .invoke(&tl::functions::account::GetContactSignUpNotification {})
            .await?;
        Ok(!silent)
    }

    /// Changes whether you are notified when one of your contacts joins Telegram.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn notify_of_new_contacts(&self, notify: bool) -> Result<(), InvocationError> {
        let silent = !notify;
        self.invoke(&tl::functions::account::SetContactSignUpNotification { silent })
            .await
            .map(drop)
    }
}
