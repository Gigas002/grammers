// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in contacts management (`contacts.getContacts`, `addContact`, `deleteContacts`, `importContacts`),
//! and blocking people.

#![cfg(feature = "contacts")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;

mod blocked;

pub use blocked::{BlockFromReplies, BlockList, BlockedIter, BlockedPeer};

/// An entry in the user's Telegram contact list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEntry {
    pub user_id: i64,
    pub mutual: bool,
}

impl From<tl::enums::Contact> for ContactEntry {
    fn from(raw: tl::enums::Contact) -> Self {
        let tl::enums::Contact::Contact(c) = raw;
        Self {
            user_id: c.user_id,
            mutual: c.mutual,
        }
    }
}

/// Input contact for [`Client::import_contacts`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewContact {
    pub client_id: i64,
    pub phone: String,
    pub first_name: String,
    pub last_name: String,
}

impl From<NewContact> for tl::enums::InputContact {
    fn from(c: NewContact) -> Self {
        tl::types::InputPhoneContact {
            client_id: c.client_id,
            phone: c.phone,
            first_name: c.first_name,
            last_name: c.last_name,
            note: None,
        }
        .into()
    }
}

/// Result returned by [`Client::import_contacts`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedContactsResult {
    /// Pairs of `(client_id, telegram_user_id)` that matched registered users.
    pub imported: Vec<(i64, i64)>,
    /// Client IDs that should be retried later.
    pub retry_contacts: Vec<i64>,
}

impl Client {
    /// Fetch all contacts and cache their user peers (`contacts.getContacts`).
    pub async fn contacts(&self) -> Result<Vec<ContactEntry>, InvocationError> {
        match self
            .invoke(&tl::functions::contacts::GetContacts { hash: 0 })
            .await?
        {
            tl::enums::contacts::Contacts::Contacts(c) => {
                let _ = self.build_peer_map(c.users, Vec::new()).await;
                Ok(c.contacts.into_iter().map(Into::into).collect())
            }
            tl::enums::contacts::Contacts::NotModified => Ok(Vec::new()),
        }
    }

    /// Add or update an existing Telegram user as a contact (`contacts.addContact`).
    pub async fn add_contact<C: Into<PeerRef>>(
        &self,
        user: C,
        first_name: &str,
        last_name: &str,
        phone: &str,
        share_phone_number: bool,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::contacts::AddContact {
            add_phone_privacy_exception: share_phone_number,
            id: user.into().into(),
            first_name: first_name.to_string(),
            last_name: last_name.to_string(),
            phone: phone.to_string(),
            note: None,
        })
        .await
        .map(drop)
    }

    /// Remove users from the contact list (`contacts.deleteContacts`).
    pub async fn delete_contacts(&self, users: Vec<PeerRef>) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::contacts::DeleteContacts {
            id: users.into_iter().map(Into::into).collect(),
        })
        .await
        .map(drop)
    }

    /// Import phone-book contacts (`contacts.importContacts`).
    pub async fn import_contacts(
        &self,
        contacts: Vec<NewContact>,
    ) -> Result<ImportedContactsResult, InvocationError> {
        let tl::enums::contacts::ImportedContacts::Contacts(res) = self
            .invoke(&tl::functions::contacts::ImportContacts {
                contacts: contacts.into_iter().map(Into::into).collect(),
            })
            .await?;

        let _ = self.build_peer_map(res.users, Vec::new()).await;
        let imported = res
            .imported
            .into_iter()
            .map(|entry| {
                let tl::enums::ImportedContact::Contact(c) = entry;
                (c.client_id, c.user_id)
            })
            .collect();

        Ok(ImportedContactsResult {
            imported,
            retry_contacts: res.retry_contacts,
        })
    }
}

#[cfg(test)]
mod tests;
