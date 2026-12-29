// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::time::Duration;

use grammers_tl_types as tl;

use super::{Attribute, Document, Downloadable, InputVideo, Photo, PhotoSize, Uploaded};

#[test]
fn expired_media_has_no_information() {
    let photo = Photo::from_raw_media(tl::types::MessageMediaPhoto {
        spoiler: false,
        live_photo: false,
        photo: None,
        ttl_seconds: Some(5),
        video: None,
    });
    assert_eq!(photo.id(), 0);
    assert_eq!(photo.size(), None);

    let document = Document::from_raw_media(tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: None,
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: Some(5),
    });
    assert_eq!(document.id(), 0);
    assert_eq!(document.name(), None);
    assert_eq!(document.size(), None);
}

#[test]
fn very_long_durations_are_shortened() {
    let voice = Attribute::Voice {
        duration: Duration::MAX,
        waveform: None,
    };
    let tl::enums::DocumentAttribute::Audio(voice) = voice.into() else {
        panic!("not audio")
    };
    assert_eq!(voice.duration, i32::MAX);

    let file = Uploaded::from_raw(
        tl::types::InputFile {
            id: 1,
            parts: 1,
            name: "a.mp4".to_owned(),
            md5_checksum: String::new(),
        }
        .into(),
    );
    let video = InputVideo::new(file).video_timestamp(Some(Duration::MAX));
    let tl::enums::InputMedia::UploadedDocument(video) = video.into() else {
        panic!("not a document")
    };
    assert_eq!(video.video_timestamp, Some(i32::MAX));
}

#[test]
fn outlines_have_decimal_numbers() {
    let size = PhotoSize::make_from(
        &tl::types::PhotoPathSize {
            r#type: "j".to_owned(),
            // The commands and separators that numbers may have, and every kind of number.
            bytes: vec![12, 128 + 63, 64 + 5, 192 + 26, 7, 255],
        }
        .into(),
        &tl::types::Photo {
            has_stickers: false,
            id: 1,
            access_hash: 1,
            file_reference: vec![],
            date: 1,
            sizes: vec![],
            video_sizes: None,
            dc_id: 1,
        },
    );
    let svg = String::from_utf8(size.to_data().unwrap()).unwrap();
    assert!(svg.contains(r#"<path d="M12,63-5a7,z"/>"#), "{svg}");
}
