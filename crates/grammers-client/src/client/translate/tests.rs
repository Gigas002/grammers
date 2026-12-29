// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::{PeerAuth, PeerId, PeerRef};
use grammers_tl_types as tl;

use super::{
    TranslateOptions, TranslatedText, build_translate_messages_request,
    build_translate_texts_request, decode_translated_text,
};

#[test]
fn build_message_translation_request_sets_peer_ids_and_tone() {
    let peer = PeerRef {
        id: PeerId::user(42).expect("valid user id"),
        auth: PeerAuth::from_hash(99),
    };
    let req = build_translate_messages_request(
        peer,
        vec![10, 11],
        TranslateOptions::new("en").tone("formal"),
    );
    assert!(req.peer.is_some());
    assert_eq!(req.id, Some(vec![10, 11]));
    assert!(req.text.is_none());
    assert_eq!(req.to_lang, "en");
    assert_eq!(req.tone.as_deref(), Some("formal"));
}

#[test]
fn build_text_translation_request_preserves_entities() {
    let item = TranslatedText {
        text: "こんにちは".to_owned(),
        entities: vec![
            tl::types::MessageEntityBold {
                offset: 0,
                length: 5,
            }
            .into(),
        ],
    };
    let req = build_translate_texts_request(vec![item], TranslateOptions::new("en"));
    assert!(req.peer.is_none());
    assert!(req.id.is_none());
    assert_eq!(req.to_lang, "en");
    assert!(req.tone.is_none());
    let texts = req.text.expect("texts present");
    assert_eq!(texts.len(), 1);
    let tl::enums::TextWithEntities::Entities(raw) = &texts[0];
    assert_eq!(raw.text, "こんにちは");
    assert_eq!(raw.entities.len(), 1);
}

#[test]
fn decode_translated_text_round_trips_entities() {
    let raw = tl::enums::messages::TranslatedText::TranslateResult(
        tl::types::messages::TranslateResult {
            result: vec![
                tl::types::TextWithEntities {
                    text: "Hello".to_owned(),
                    entities: vec![
                        tl::types::MessageEntityItalic {
                            offset: 0,
                            length: 5,
                        }
                        .into(),
                    ],
                }
                .into(),
            ],
        },
    );
    let decoded = decode_translated_text(raw);
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].text, "Hello");
    assert_eq!(decoded[0].entities.len(), 1);
    assert_eq!(TranslatedText::plain("plain").entities.len(), 0);
}
