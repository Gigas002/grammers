// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use super::*;

/// A file with any size and extension.
struct File {
    size: &'static str,
    extension: Option<&'static str>,
}

impl Downloadable for File {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        let location = tl::types::InputDocumentFileLocation {
            id: -2,
            access_hash: 0,
            file_reference: Vec::new(),
            thumb_size: self.size.to_owned(),
        };
        Some(location.into())
    }

    fn file_extension(&self) -> Option<String> {
        self.extension.map(str::to_owned)
    }
}

#[test]
fn names_say_what_a_file_is() {
    let chats = [
        None,
        Some(PeerId::user_unchecked(5)),
        Some(PeerId::chat_unchecked(5)),
        Some(PeerId::channel_unchecked(5)),
    ];
    for (size, extension) in [("", Some("MP4")), ("m", None), ("", Some("../x"))] {
        let file = File { size, extension };
        let key = key(&file).unwrap();
        for chat in chats {
            let path = path(&file, &key, chat);
            assert_eq!(path.components().count(), 2);
            let name = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(parse(name), Some(Name::Complete { key: &key, chat }));
            let partial = partial_path(&path, -1);
            let partial = partial.file_name().unwrap().to_str().unwrap();
            assert_eq!(parse(partial), Some(Name::Partial));
        }
    }
}

#[test]
fn sizes_cannot_change_the_path() {
    for size in ["../../x", "a/b", "a.b", "a-b", "a_in5", "toolongsize"] {
        let extension = None;
        assert_eq!(key(&File { size, extension }), None, "{size}");
    }
}

#[test]
fn other_files_are_not_from_the_cache() {
    for name in [
        "",
        "photo.jpg",
        "photo-1.jpg",
        "photo-000000000000000g",
        "photo-0000000000000001-m-m",
        "photo-0000000000000001_in",
        "photo-0000000000000001_in0",
        "photo-0000000000000001.tar.gz",
        "video-0000000000000001.mp4",
        "photo-0000000000000001.part",
        "photo-0000000000000001.jpg.part",
        "notes.0000000000000001.part",
        "photo-0000000000000001.0000000000000001.part.0000000000000001.part",
        "document-0000000000000001 (copy).pdf",
    ] {
        assert_eq!(parse(name), None, "{name}");
    }
}
