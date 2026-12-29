// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in extended bot interaction helpers: `/start` deep links, bot command extraction,
//! and inline callback button answers.

#![cfg(feature = "bots-extended")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;
use crate::utils::generate_random_id;

/// A slash command advertised by a bot (`BotCommand`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCommandInfo {
    pub command: String,
    pub description: String,
    pub ephemeral: bool,
}

impl From<tl::enums::BotCommand> for BotCommandInfo {
    fn from(raw: tl::enums::BotCommand) -> Self {
        let tl::enums::BotCommand::Command(c) = raw;
        Self {
            command: c.command,
            description: c.description,
            ephemeral: c.ephemeral,
        }
    }
}

/// Extract typed [`BotCommandInfo`] entries from a raw [`tl::enums::BotInfo`].
pub fn extract_bot_commands(info: &tl::enums::BotInfo) -> Vec<BotCommandInfo> {
    let tl::enums::BotInfo::Info(b) = info;
    b.commands
        .as_ref()
        .map(|cmds| cmds.iter().cloned().map(Into::into).collect())
        .unwrap_or_default()
}

/// Response returned when pressing an inline keyboard callback button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCallbackAnswerInfo {
    pub alert: bool,
    pub has_url: bool,
    pub native_ui: bool,
    pub message: Option<String>,
    pub url: Option<String>,
    pub cache_time: i32,
}

impl From<tl::enums::messages::BotCallbackAnswer> for BotCallbackAnswerInfo {
    fn from(raw: tl::enums::messages::BotCallbackAnswer) -> Self {
        let tl::enums::messages::BotCallbackAnswer::Answer(a) = raw;
        Self {
            alert: a.alert,
            has_url: a.has_url,
            native_ui: a.native_ui,
            message: a.message,
            url: a.url,
            cache_time: a.cache_time,
        }
    }
}

impl Client {
    /// Start a bot with a `/start` deep-link payload (`messages.startBot`).
    pub async fn start_bot<B: Into<PeerRef>, P: Into<PeerRef>>(
        &self,
        bot: B,
        peer: P,
        start_param: &str,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::StartBot {
            bot: bot.into().into(),
            peer: peer.into().into(),
            random_id: generate_random_id(),
            start_param: start_param.to_string(),
        })
        .await
        .map(drop)
    }

    /// Press a callback or game button on a message (`messages.getBotCallbackAnswer`).
    pub async fn answer_callback_query<C: Into<PeerRef>>(
        &self,
        peer: C,
        message_id: i32,
        data: Option<Vec<u8>>,
        game: bool,
    ) -> Result<BotCallbackAnswerInfo, InvocationError> {
        let raw = self
            .invoke(&tl::functions::messages::GetBotCallbackAnswer {
                game,
                peer: peer.into().into(),
                msg_id: message_id,
                data,
                password: None,
            })
            .await?;
        Ok(raw.into())
    }
}

#[cfg(test)]
mod tests;
