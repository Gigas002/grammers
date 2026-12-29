use super::*;

#[test]
fn sticker_item_extracts_metadata_and_builds_input_document() {
    let doc = tl::types::Document {
        id: 101,
        access_hash: 202,
        file_reference: vec![1, 2, 3, 4],
        date: 1_700_000_000,
        mime_type: "image/webp".into(),
        size: 12_345,
        thumbs: None,
        video_thumbs: None,
        dc_id: 2,
        attributes: vec![
            tl::types::DocumentAttributeImageSize { w: 512, h: 512 }.into(),
            tl::types::DocumentAttributeSticker {
                mask: false,
                alt: "😎".into(),
                stickerset: tl::enums::InputStickerSet::Empty,
                mask_coords: None,
            }
            .into(),
        ],
    };

    let item = StickerItem::from_raw(tl::enums::Document::Document(doc)).unwrap();
    assert_eq!(item.id, 101);
    assert_eq!(item.access_hash, 202);
    assert_eq!(item.file_reference, vec![1, 2, 3, 4]);
    assert_eq!(item.emoji.as_deref(), Some("😎"));
    assert_eq!((item.width, item.height), (512, 512));
    assert!(!item.is_animated);
    assert!(!item.is_video);

    assert!(matches!(
        item.to_input_document(),
        tl::enums::InputDocument::Document(d) if d.id == 101 && d.access_hash == 202
    ));

    assert!(
        StickerItem::from_raw(tl::enums::Document::Empty(tl::types::DocumentEmpty {
            id: 1
        }))
        .is_none()
    );
}

#[test]
fn sticker_set_selector_conversions() {
    let by_id: tl::enums::InputStickerSet = StickerSetSelector::Id {
        id: 5,
        access_hash: 6,
    }
    .into();
    assert!(matches!(
        by_id,
        tl::enums::InputStickerSet::Id(s) if s.id == 5 && s.access_hash == 6
    ));

    let by_name: tl::enums::InputStickerSet =
        StickerSetSelector::ShortName("animals".into()).into();
    assert!(matches!(
        by_name,
        tl::enums::InputStickerSet::ShortName(s) if s.short_name == "animals"
    ));
}
