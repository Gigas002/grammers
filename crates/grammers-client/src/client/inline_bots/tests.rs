use super::*;

#[test]
fn classify_all_inline_result_kinds() {
    let cases = [
        ("article", InlineResultKind::Article),
        ("photo", InlineResultKind::Photo),
        ("gif", InlineResultKind::Gif),
        ("mpeg4_gif", InlineResultKind::Mpeg4Gif),
        ("video", InlineResultKind::Video),
        ("audio", InlineResultKind::Audio),
        ("voice", InlineResultKind::Voice),
        ("file", InlineResultKind::Document),
        ("document", InlineResultKind::Document),
        ("geo", InlineResultKind::Location),
        ("location", InlineResultKind::Location),
        ("venue", InlineResultKind::Venue),
        ("contact", InlineResultKind::Contact),
        ("sticker", InlineResultKind::Sticker),
        ("game", InlineResultKind::Game),
    ];

    for (raw, expected) in cases {
        assert_eq!(classify_inline_result(raw, false, None), expected);
    }

    let voice_doc = tl::types::Document {
        id: 1,
        access_hash: 2,
        file_reference: vec![],
        date: 0,
        mime_type: "audio/ogg".into(),
        size: 100,
        thumbs: None,
        video_thumbs: None,
        dc_id: 2,
        attributes: vec![
            tl::types::DocumentAttributeAudio {
                voice: true,
                duration: 5,
                title: None,
                performer: None,
                waveform: None,
            }
            .into(),
        ],
    };
    assert_eq!(
        classify_inline_result("unknown", false, Some(&voice_doc)),
        InlineResultKind::Voice
    );
    assert_eq!(
        classify_inline_result("unknown", true, None),
        InlineResultKind::Photo
    );
    assert_eq!(
        classify_inline_result("custom", false, None),
        InlineResultKind::Other("custom".into())
    );
}
