// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use super::*;

fn document(mime_type: &str, attributes: Vec<tl::enums::DocumentAttribute>) -> tl::types::Document {
    tl::types::Document {
        id: 1,
        access_hash: 0,
        file_reference: Vec::new(),
        date: 0,
        mime_type: mime_type.to_owned(),
        size: 0,
        thumbs: None,
        video_thumbs: None,
        dc_id: 2,
        attributes,
    }
}

fn media(document: tl::types::Document) -> Document {
    Document::from_raw_media(tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(document.into()),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    })
}

fn video(round_message: bool) -> tl::enums::DocumentAttribute {
    tl::types::DocumentAttributeVideo {
        round_message,
        supports_streaming: false,
        nosound: false,
        duration: 1.0,
        w: 1,
        h: 1,
        preload_prefix_size: None,
        video_start_ts: None,
        video_codec: None,
    }
    .into()
}

fn audio(voice: bool) -> tl::enums::DocumentAttribute {
    tl::types::DocumentAttributeAudio {
        voice,
        duration: 1,
        title: None,
        performer: None,
        waveform: None,
    }
    .into()
}

fn sticker() -> tl::enums::DocumentAttribute {
    tl::types::DocumentAttributeSticker {
        mask: false,
        alt: String::new(),
        stickerset: tl::enums::InputStickerSet::Empty,
        mask_coords: None,
    }
    .into()
}

#[test]
fn documents_have_a_kind() {
    let animated = tl::enums::DocumentAttribute::Animated;
    let cases = [
        (vec![], FileKind::Document),
        (vec![video(false)], FileKind::Video),
        (vec![video(false), animated.clone()], FileKind::Animation),
        (vec![animated, video(false)], FileKind::Animation),
        (vec![video(true)], FileKind::VideoNote),
        (vec![audio(false)], FileKind::Audio),
        (vec![audio(true)], FileKind::VoiceNote),
        (vec![video(false), sticker()], FileKind::Sticker),
    ];
    for (attributes, kind) in cases {
        let document = media(document("", attributes));
        assert_eq!(FileKind::of_document(&document), kind);
    }
}

#[test]
fn documents_have_an_extension() {
    let name = |name: &str| {
        let file_name = name.to_owned();
        vec![tl::types::DocumentAttributeFilename { file_name }.into()]
    };
    let cases = [
        (name("a.tar.gz"), "application/gzip", Some("gz")),
        (name("README"), "text/plain", None),
        (vec![], "video/mp4", Some("mp4")),
        (vec![], "audio/mpeg", Some("mp3")),
        (vec![], "", None),
    ];
    for (attributes, mime_type, extension) in cases {
        let document = media(document(mime_type, attributes));
        assert_eq!(document_extension(&document).as_deref(), extension);
    }
}
