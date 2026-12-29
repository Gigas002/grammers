use super::*;

#[test]
fn utf16_utf8_surrogate_and_zwj_boundaries() {
    let text = "a🦀b🤷🏽‍♀️c";
    // 'a' = 1 u16 (1 byte)
    // '🦀' = 2 u16 (4 bytes) -> u16 1..3, bytes 1..5
    // 'b' = 1 u16 (1 byte) -> u16 3..4, bytes 5..6
    // '🤷🏽‍♀️' = 7 u16 -> u16 4..11
    // 'c' = 1 u16 (1 byte) -> u16 11..12
    assert_eq!(utf16_offset_to_utf8(text, -5), 0);
    assert_eq!(utf16_offset_to_utf8(text, 0), 0);
    assert_eq!(utf16_offset_to_utf8(text, 1), 1);
    // Mid-surrogate offset 2 snaps cleanly to char start (byte 1) without panicking.
    assert_eq!(utf16_offset_to_utf8(text, 2), 1);
    assert_eq!(utf16_offset_to_utf8(text, 3), 5);
    assert_eq!(utf16_offset_to_utf8(text, 999), text.len());

    // Range ending mid-surrogate snaps up to cover the whole emoji.
    let range = utf16_range_to_utf8(text, 1, 1).unwrap();
    assert_eq!(&text[range], "🦀");

    let zwj_range = utf16_range_to_utf8(text, 4, 7).unwrap();
    assert_eq!(&text[zwj_range.clone()], "🤷🏽‍♀️");
    assert_eq!(utf8_offset_to_utf16(text, zwj_range.start), 4);
    assert_eq!(utf8_offset_to_utf16(text, zwj_range.end), 11);

    // Zero or negative lengths yield None.
    assert_eq!(utf16_range_to_utf8(text, 0, 0), None);
    assert_eq!(utf16_range_to_utf8(text, 0, -3), None);
    assert_eq!(utf16_range_to_utf8(text, 999, 5), None);
}

#[test]
fn decode_and_encode_all_layer_238_entities() {
    let text = "Hello 🦀 world!";
    let flags = FormattedDateFlags {
        relative: false,
        short_time: true,
        long_time: false,
        short_date: false,
        long_date: true,
        day_of_week: true,
    };

    let kinds = vec![
        EntityKind::Unknown,
        EntityKind::Mention,
        EntityKind::Hashtag,
        EntityKind::BotCommand,
        EntityKind::Url,
        EntityKind::Email,
        EntityKind::Bold,
        EntityKind::Italic,
        EntityKind::Code,
        EntityKind::Pre {
            language: "rust".into(),
        },
        EntityKind::TextUrl {
            url: "https://example.com".into(),
        },
        EntityKind::MentionName { user_id: 42 },
        EntityKind::InputMentionName {
            user_id: 7,
            access_hash: 99,
        },
        EntityKind::Phone,
        EntityKind::Cashtag,
        EntityKind::Underline,
        EntityKind::Strike,
        EntityKind::Blockquote { collapsed: true },
        EntityKind::BankCard,
        EntityKind::Spoiler,
        EntityKind::CustomEmoji {
            document_id: 123_456_789,
        },
        EntityKind::FormattedDate {
            date: 1_790_503_994,
            flags,
        },
        EntityKind::DiffInsert,
        EntityKind::DiffReplace {
            old_text: "old".into(),
        },
        EntityKind::DiffDelete,
        EntityKind::TonAddress,
    ];

    let typed: Vec<TypedEntity> = kinds
        .into_iter()
        .map(|kind| TypedEntity {
            range: 6..10, // "🦀"
            kind,
        })
        .collect();

    let raw = encode_entities(text, &typed);
    assert_eq!(raw.len(), typed.len());
    let roundtrip = decode_entities(text, &raw);
    assert_eq!(roundtrip, typed);
}

#[test]
fn decode_ignores_malformed_entity_bounds() {
    let text = "hi 🦀";
    let bad: Vec<tl::enums::MessageEntity> = vec![
        tl::types::MessageEntityBold {
            offset: -10,
            length: 0,
        }
        .into(),
        tl::types::MessageEntityItalic {
            offset: 100,
            length: 5,
        }
        .into(),
        tl::types::MessageEntityStrike {
            offset: 0,
            length: -2,
        }
        .into(),
    ];
    assert!(decode_entities(text, &bad).is_empty());
}

#[test]
fn parse_telegram_markdown_full_syntax() {
    let input = "**bold** __italic__ ~~strike~~ ||spoiler|| `code` [**link**](https://example.com) [bob](tg://user?id=42) [bad](tg://user?id=nope)\n```rust\nlet x = 1;\n```\n> line 1\n> **line 2**\nafter";
    let (text, entities) = parse_telegram_markdown(input);
    assert_eq!(
        text,
        "bold italic strike spoiler code link bob bad\nlet x = 1;\nline 1\nline 2\nafter"
    );

    let decoded = decode_entities(&text, &entities);
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::Bold && &text[e.range.clone()] == "bold")
    );
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::Italic && &text[e.range.clone()] == "italic")
    );
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::Strike && &text[e.range.clone()] == "strike")
    );
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::Spoiler && &text[e.range.clone()] == "spoiler")
    );
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::Code && &text[e.range.clone()] == "code")
    );
    assert!(decoded.iter().any(|e| {
        e.kind
            == EntityKind::TextUrl {
                url: "https://example.com".into(),
            }
            && &text[e.range.clone()] == "link"
    }));
    assert!(
        decoded
            .iter()
            .any(|e| e.kind == EntityKind::MentionName { user_id: 42 }
                && &text[e.range.clone()] == "bob")
    );
    assert!(decoded.iter().any(|e| {
        e.kind
            == EntityKind::TextUrl {
                url: "tg://user?id=nope".into(),
            }
            && &text[e.range.clone()] == "bad"
    }));
    assert!(decoded.iter().any(|e| {
        e.kind
            == EntityKind::Pre {
                language: "rust".into(),
            }
            && &text[e.range.clone()] == "let x = 1;"
    }));
    assert!(decoded.iter().any(|e| {
        e.kind == EntityKind::Blockquote { collapsed: false }
            && &text[e.range.clone()] == "line 1\nline 2"
    }));
}

#[test]
fn parse_telegram_markdown_escapes_and_unclosed_never_panic() {
    let (text, entities) = parse_telegram_markdown(r"\*\*not bold\*\* **unclosed [broken](url");
    assert_eq!(text, "**not bold** **unclosed [broken](url");
    assert!(entities.is_empty());
}

#[test]
fn deeply_nested_entities_do_not_overflow_the_stack() {
    let levels = 20_000;
    let input = format!("{}a{}", "[".repeat(levels), "](b)".repeat(levels));
    let (text, entities) = parse_telegram_markdown(&input);
    assert_eq!(entities.len(), MAX_NESTING);
    assert!(text.contains("[a](b)"));
}
