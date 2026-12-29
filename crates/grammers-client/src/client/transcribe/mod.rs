// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in voice/video-note audio transcription wrappers (`messages.transcribeAudio`,
//! `messages.transcribeAudioFile`, `messages.rateTranscribedAudio`).

#![cfg(feature = "transcribe")]

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;

/// Result of a Telegram voice or video-note transcription request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscribedAudio {
    /// `true` while Telegram is still refining the transcription asynchronously.
    pub pending: bool,
    /// Server-assigned identifier for matching follow-up `updateTranscribedAudio` events and ratings.
    pub transcription_id: i64,
    /// Current transcribed text (may be partial while `pending` is `true`).
    pub text: String,
    /// Remaining free trial transcriptions for non-Premium accounts, if reported.
    pub trial_remains_num: Option<i32>,
    /// Unix timestamp when the free trial quota resets, if reported.
    pub trial_remains_until_date: Option<i32>,
}

impl TranscribedAudio {
    /// Returns `true` once the transcription is finalized (`!self.pending`).
    pub fn is_complete(&self) -> bool {
        !self.pending
    }
}

impl From<tl::enums::messages::TranscribedAudio> for TranscribedAudio {
    fn from(raw: tl::enums::messages::TranscribedAudio) -> Self {
        match raw {
            tl::enums::messages::TranscribedAudio::Audio(a) => Self {
                pending: a.pending,
                transcription_id: a.transcription_id,
                text: a.text,
                trial_remains_num: a.trial_remains_num,
                trial_remains_until_date: a.trial_remains_until_date,
            },
        }
    }
}

impl Client {
    /// Request transcription of a voice or video note message (`msg_id`) in `peer`.
    pub async fn transcribe_audio(
        &self,
        peer: impl Into<PeerRef>,
        msg_id: i32,
    ) -> Result<TranscribedAudio, InvocationError> {
        let raw = self
            .invoke(&tl::functions::messages::TranscribeAudio {
                peer: peer.into().into(),
                msg_id,
            })
            .await?;
        Ok(TranscribedAudio::from(raw))
    }

    /// Request transcription of an uploaded audio file directly (`messages.transcribeAudioFile`).
    pub async fn transcribe_audio_file(
        &self,
        file: tl::enums::InputFile,
    ) -> Result<TranscribedAudio, InvocationError> {
        let raw = self
            .invoke(&tl::functions::messages::TranscribeAudioFile { file })
            .await?;
        Ok(TranscribedAudio::from(raw))
    }

    /// Submit thumbs-up/thumbs-down quality feedback for a completed transcription.
    pub async fn rate_transcribed_audio(
        &self,
        peer: impl Into<PeerRef>,
        msg_id: i32,
        transcription_id: i64,
        good: bool,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::messages::RateTranscribedAudio {
            peer: peer.into().into(),
            msg_id,
            transcription_id,
            good,
        })
        .await
    }
}

#[cfg(test)]
mod tests;
