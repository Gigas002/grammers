use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::client::tests::{all_options, chat};
use crate::test_server;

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

#[tokio::test]
async fn results_are_sent_with_every_option() {
    let client = test_server::client(|_, request| {
        let request =
            tl::functions::messages::SendInlineBotResult::from_boxed_bytes(request).unwrap();
        assert!(request.silent && request.background && request.clear_draft && request.hide_via);
        assert_eq!((request.query_id, request.id.as_str()), (3, "a"));
        assert_eq!(request.reply_to, all_options().raw_reply_to(true));
        assert_eq!(request.schedule_date, Some(1000));
        assert_eq!(request.send_as, Some(chat().into()));
        assert_eq!(request.allow_paid_stars, Some(9));
        Ok(tl::enums::Updates::TooLong.to_bytes())
    })
    .await;
    let result = InlineResult {
        raw: tl::types::BotInlineMediaResult {
            id: "a".to_string(),
            r#type: "photo".to_string(),
            photo: None,
            document: None,
            title: None,
            description: None,
            send_message: tl::types::BotInlineMessageMediaAuto {
                invert_media: false,
                message: String::new(),
                entities: None,
                reply_markup: None,
            }
            .into(),
        }
        .into(),
        client,
        query_id: 3,
    };

    let options = InlineSendOptions::new()
        .hide_via(true)
        .options(all_options());
    result.send_with_options(chat(), options).await.unwrap();
}
