// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_tl_types as tl;

use super::TranscribedAudio;

#[test]
fn decode_pending_transcribed_audio_with_trial_quota() {
    let raw = tl::enums::messages::TranscribedAudio::Audio(tl::types::messages::TranscribedAudio {
        pending: true,
        transcription_id: 987_654_321,
        text: "partial transcript...".to_owned(),
        trial_remains_num: Some(1),
        trial_remains_until_date: Some(1_700_086_400),
    });

    let decoded = TranscribedAudio::from(raw);
    assert!(decoded.pending);
    assert!(!decoded.is_complete());
    assert_eq!(decoded.transcription_id, 987_654_321);
    assert_eq!(decoded.text, "partial transcript...");
    assert_eq!(decoded.trial_remains_num, Some(1));
    assert_eq!(decoded.trial_remains_until_date, Some(1_700_086_400));
}

#[test]
fn decode_completed_transcribed_audio() {
    let raw = tl::enums::messages::TranscribedAudio::Audio(tl::types::messages::TranscribedAudio {
        pending: false,
        transcription_id: 42,
        text: "done".to_owned(),
        trial_remains_num: None,
        trial_remains_until_date: None,
    });

    let decoded = TranscribedAudio::from(raw);
    assert!(decoded.is_complete());
    assert_eq!(decoded.text, "done");
    assert_eq!(decoded.trial_remains_num, None);
}
