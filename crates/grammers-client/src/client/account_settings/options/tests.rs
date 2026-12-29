// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_tl_types::functions::account;
use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server;

/// What Telegram keeps for the account.
#[derive(Default)]
struct Account {
    offline: bool,
    sensitive: bool,
    silent: bool,
}

#[tokio::test]
async fn settings_are_kept_by_telegram() {
    let account = Arc::new(Mutex::new(Account::default()));
    let kept = Arc::clone(&account);
    let client = test_server::client(move |_, request| {
        let mut account = kept.lock().unwrap();
        if let Ok(request) = account::UpdateStatus::from_boxed_bytes(request) {
            account.offline = request.offline;
        } else if let Ok(request) = account::SetContentSettings::from_boxed_bytes(request) {
            account.sensitive = request.sensitive_enabled;
        } else if let Ok(request) = account::SetContactSignUpNotification::from_boxed_bytes(request)
        {
            account.silent = request.silent;
        } else if account::GetContentSettings::from_boxed_bytes(request).is_ok() {
            let settings = tl::types::account::ContentSettings {
                sensitive_enabled: account.sensitive,
                sensitive_can_change: true,
            };
            return Ok(tl::enums::account::ContentSettings::from(settings).to_bytes());
        } else {
            account::GetContactSignUpNotification::from_boxed_bytes(request).unwrap();
            return Ok(account.silent.to_bytes());
        }
        Ok(true.to_bytes())
    })
    .await;

    for online in [false, true] {
        client.set_online(online).await.unwrap();
        assert_eq!(account.lock().unwrap().offline, !online);
    }
    for is_shown in [true, false] {
        client.show_sensitive_content(is_shown).await.unwrap();
        let expected = SensitiveContent {
            is_shown,
            can_change: true,
        };
        assert_eq!(client.sensitive_content().await.unwrap(), expected);
    }
    for notify in [false, true] {
        client.notify_of_new_contacts(notify).await.unwrap();
        assert_eq!(client.is_notified_of_new_contacts().await.unwrap(), notify);
    }
}
