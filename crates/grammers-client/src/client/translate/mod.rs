// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in message and text translation wrappers (`messages.translateText`,
//! `messages.togglePeerTranslations`).

#![cfg(feature = "translate")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;

/// A translated or translatable rich-text payload (`TextWithEntities`).
#[derive(Clone, Debug, PartialEq)]
pub struct TranslatedText {
    /// UTF-8 message text.
    pub text: String,
    /// Formatting entities aligned to `text` (UTF-16 offsets per Telegram TL).
    pub entities: Vec<tl::enums::MessageEntity>,
}

impl TranslatedText {
    /// Construct a plain-text entry with no formatting entities.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            entities: Vec::new(),
        }
    }
}

impl From<tl::enums::TextWithEntities> for TranslatedText {
    fn from(raw: tl::enums::TextWithEntities) -> Self {
        match raw {
            tl::enums::TextWithEntities::Entities(t) => Self {
                text: t.text,
                entities: t.entities,
            },
        }
    }
}

impl From<TranslatedText> for tl::enums::TextWithEntities {
    fn from(value: TranslatedText) -> Self {
        tl::types::TextWithEntities {
            text: value.text,
            entities: value.entities,
        }
        .into()
    }
}

/// Options controlling a Telegram translation request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslateOptions {
    /// Target ISO 639-1 language code (for example `"en"`, `"ja"`, `"uk"`).
    pub to_lang: String,
    /// Optional Layer 238 translation tone hint (for example `"formal"`, `"neutral"`, `"casual"`).
    pub tone: Option<String>,
}

impl TranslateOptions {
    /// Create translation options targeting `to_lang` with default tone.
    pub fn new(to_lang: impl Into<String>) -> Self {
        Self {
            to_lang: to_lang.into(),
            tone: None,
        }
    }

    /// Set an optional translation tone hint.
    pub fn tone(mut self, tone: impl Into<String>) -> Self {
        self.tone = Some(tone.into());
        self
    }
}

pub(crate) fn build_translate_messages_request(
    peer: PeerRef,
    ids: Vec<i32>,
    options: TranslateOptions,
) -> tl::functions::messages::TranslateText {
    tl::functions::messages::TranslateText {
        peer: Some(peer.into()),
        id: Some(ids),
        text: None,
        to_lang: options.to_lang,
        tone: options.tone,
    }
}

pub(crate) fn build_translate_texts_request(
    texts: Vec<TranslatedText>,
    options: TranslateOptions,
) -> tl::functions::messages::TranslateText {
    tl::functions::messages::TranslateText {
        peer: None,
        id: None,
        text: Some(texts.into_iter().map(Into::into).collect()),
        to_lang: options.to_lang,
        tone: options.tone,
    }
}

pub(crate) fn decode_translated_text(
    raw: tl::enums::messages::TranslatedText,
) -> Vec<TranslatedText> {
    match raw {
        tl::enums::messages::TranslatedText::TranslateResult(r) => {
            r.result.into_iter().map(TranslatedText::from).collect()
        }
    }
}

impl Client {
    /// Translate one or more messages in `peer` into `options.to_lang`.
    pub async fn translate_messages(
        &self,
        peer: impl Into<PeerRef>,
        ids: Vec<i32>,
        options: TranslateOptions,
    ) -> Result<Vec<TranslatedText>, InvocationError> {
        let req = build_translate_messages_request(peer.into(), ids, options);
        let raw = self.invoke(&req).await?;
        Ok(decode_translated_text(raw))
    }

    /// Translate arbitrary rich-text snippets without referencing stored messages.
    pub async fn translate_texts(
        &self,
        texts: Vec<TranslatedText>,
        options: TranslateOptions,
    ) -> Result<Vec<TranslatedText>, InvocationError> {
        let req = build_translate_texts_request(texts, options);
        let raw = self.invoke(&req).await?;
        Ok(decode_translated_text(raw))
    }

    /// Enable or disable the real-time translation bar for `peer`.
    pub async fn toggle_peer_translations(
        &self,
        peer: impl Into<PeerRef>,
        disabled: bool,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::messages::TogglePeerTranslations {
            disabled,
            peer: peer.into().into(),
        })
        .await
    }
}

#[cfg(test)]
mod tests;
