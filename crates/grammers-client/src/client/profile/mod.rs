// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in profiles: the full information of users, groups and channels, and changing one's own.

#![cfg(feature = "profile")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerKind, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use crate::peer::{FullChat, FullUser, User};

#[cfg(test)]
mod tests;

impl Client {
    /// Fetches everything about a user, such as their biography and birthday.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(user: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// let profile = client.full_user(user).await?;
    /// println!("{}: {}", profile.user().full_name(), profile.bio().unwrap_or("-"));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the peer isn't a user, or if the request fails.
    pub async fn full_user<U: Into<PeerRef>>(&self, user: U) -> Result<FullUser, InvocationError> {
        let user = user.into();
        if user.id.kind() != PeerKind::User {
            return Err(InvocationError::Dropped("the peer is not a user"));
        }
        let tl::enums::users::UserFull::Full(full) = self
            .invoke(&tl::functions::users::GetFullUser { id: user.into() })
            .await?;
        let tl::enums::UserFull::Full(raw) = full.full_user;
        let peers = self.build_peer_map(full.users, full.chats).await;
        FullUser::new(raw, peers).ok_or(InvocationError::Dropped(
            "the response does not have the user",
        ))
    }

    /// Fetches everything about a group, channel or community, such as its description and invite
    /// link. Small groups have their members too.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(chat: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// let profile = client.full_chat(chat).await?;
    /// println!("{:?} members. {}", profile.members_count(), profile.description());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the peer is a user, or if the request fails.
    pub async fn full_chat<C: Into<PeerRef>>(&self, chat: C) -> Result<FullChat, InvocationError> {
        let chat = chat.into();
        let full = match chat.id.kind() {
            PeerKind::User => {
                return Err(InvocationError::Dropped("the peer is a user, not a chat"));
            }
            PeerKind::Chat => {
                self.invoke(&tl::functions::messages::GetFullChat {
                    chat_id: chat.into(),
                })
                .await?
            }
            PeerKind::Channel => {
                self.invoke(&tl::functions::channels::GetFullChannel {
                    channel: chat.into(),
                })
                .await?
            }
        };
        let tl::enums::messages::ChatFull::Full(full) = full;
        let peers = self.build_peer_map(full.users, full.chats).await;
        FullChat::new(full.full_chat, peers).ok_or(InvocationError::Dropped(
            "the response does not have the chat",
        ))
    }

    /// Changes your name. The last name can be empty.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because the first name is empty.
    pub async fn set_name(
        &self,
        first_name: &str,
        last_name: &str,
    ) -> Result<User, InvocationError> {
        self.update_profile(tl::functions::account::UpdateProfile {
            first_name: Some(first_name.to_owned()),
            last_name: Some(last_name.to_owned()),
            about: None,
        })
        .await
    }

    /// Changes your biography, or removes it if it's empty.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because it's too long.
    pub async fn set_bio(&self, bio: &str) -> Result<User, InvocationError> {
        self.update_profile(tl::functions::account::UpdateProfile {
            first_name: None,
            last_name: None,
            about: Some(bio.to_owned()),
        })
        .await
    }

    /// Changes your username, or removes it if it's empty. Nothing happens if it's already yours.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because someone else has it.
    pub async fn set_username(&self, username: &str) -> Result<User, InvocationError> {
        let username = username.to_owned();
        match self
            .invoke(&tl::functions::account::UpdateUsername { username })
            .await
        {
            Ok(user) => Ok(User::from_raw(self, user)),
            Err(error) if error.is("USERNAME_NOT_MODIFIED") => self.get_me().await,
            Err(error) => Err(error),
        }
    }

    async fn update_profile(
        &self,
        request: tl::functions::account::UpdateProfile,
    ) -> Result<User, InvocationError> {
        let user = self.invoke(&request).await?;
        Ok(User::from_raw(self, user))
    }
}
