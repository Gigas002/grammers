use super::*;

#[test]
fn parse_leading() {
    let (text, entities) = parse_markdown_message("**Hello** world!");
    assert_eq!(text, "Hello world!");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityBold {
                offset: 0,
                length: 5
            }
            .into()
        ]
    );
}

#[test]
fn parse_trailing() {
    let (text, entities) = parse_markdown_message("Hello **world!**");
    assert_eq!(text, "Hello world!");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityBold {
                offset: 6,
                length: 6
            }
            .into()
        ]
    );
}

#[test]
fn parse_emoji() {
    let (text, entities) = parse_markdown_message("A **little 🦀** here");
    assert_eq!(text, "A little 🦀 here");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityBold {
                offset: 2,
                length: 9
            }
            .into()
        ]
    );
}

#[test]
fn parse_all_entities() {
    let (text, entities) = parse_markdown_message(
        "Some **bold** (__strong__), *italics* (_cursive_), inline `code`, \
        a\n```rust\npre\n```\nblock, a [**link**](https://example.com), and \
        [mentions](tg://user?id=12345678)",
    );

    assert_eq!(
        text,
        "Some bold (strong), italics (cursive), inline code, a\n\npre\nblock, a link, and mentions"
    );
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityBold {
                offset: 5,
                length: 4
            }
            .into(),
            tl::types::MessageEntityBold {
                offset: 11,
                length: 6
            }
            .into(),
            tl::types::MessageEntityItalic {
                offset: 20,
                length: 7
            }
            .into(),
            tl::types::MessageEntityItalic {
                offset: 29,
                length: 7
            }
            .into(),
            tl::types::MessageEntityCode {
                offset: 46,
                length: 4
            }
            .into(),
            tl::types::MessageEntityPre {
                offset: 55,
                length: 4,
                language: "rust".to_string()
            }
            .into(),
            tl::types::MessageEntityTextUrl {
                offset: 68,
                length: 4,
                url: "https://example.com".to_string()
            }
            .into(),
            tl::types::MessageEntityBold {
                offset: 68,
                length: 4,
            }
            .into(),
            tl::types::MessageEntityMentionName {
                offset: 78,
                length: 8,
                user_id: 12345678
            }
            .into(),
        ]
    );
}

#[test]
fn parse_nested_entities() {
    // CommonMark won't allow the following: "Some **bold _both** italics_"
    let (text, entities) = parse_markdown_message("Some **bold _both_** _italics_");
    assert_eq!(text, "Some bold both italics");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityBold {
                offset: 5,
                length: 9
            }
            .into(),
            tl::types::MessageEntityItalic {
                offset: 10,
                length: 4
            }
            .into(),
            tl::types::MessageEntityItalic {
                offset: 15,
                length: 7
            }
            .into(),
        ]
    );
}

#[test]
fn parse_then_unparse() {
    let markdown = "Some **bold 🤷🏽‍♀️**, _italics_, inline `🤷🏽‍♀️ code`, \
    a\n\n```rust\npre\n```\nblock, a [**link**](https://example.com), and \
    [mentions](tg://user?id=12345678)";
    let (text, entities) = parse_markdown_message(markdown);
    let generated = generate_markdown_message(&text, &entities);
    assert_eq!(generated, markdown);
}

#[test]
fn parse_then_unparse_overlapping() {
    let markdown = "_a_[**b**](https://example.com)`c`";
    let (text, entities) = parse_markdown_message(markdown);
    let generated = generate_markdown_message(&text, &entities);
    assert_eq!(generated, markdown);
}

#[test]
fn parse_strike_spoiler_and_blockquote() {
    let (text, entities) = parse_markdown_message("~~strike~~ and ||secret||");
    assert_eq!(text, "strike and secret");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityStrike {
                offset: 0,
                length: 6
            }
            .into(),
            tl::types::MessageEntitySpoiler {
                offset: 11,
                length: 6
            }
            .into(),
        ]
    );
    assert_eq!(
        generate_markdown_message(&text, &entities),
        "~~strike~~ and ||secret||"
    );

    let (qtext, qentities) = parse_markdown_message("> quoted text");
    assert_eq!(qtext, "quoted text");
    assert_eq!(
        qentities,
        vec![
            tl::types::MessageEntityBlockquote {
                offset: 0,
                length: 11,
                collapsed: false,
            }
            .into()
        ]
    );
    assert_eq!(
        generate_markdown_message(&qtext, &qentities),
        "> quoted text"
    );
}

#[test]
fn malformed_mention_and_zero_user_id_never_panic() {
    let (text, entities) = parse_markdown_message("[bad](tg://user?id=notanumber)");
    assert_eq!(text, "bad");
    assert_eq!(
        entities,
        vec![
            tl::types::MessageEntityTextUrl {
                offset: 0,
                length: 3,
                url: "tg://user?id=notanumber".to_string(),
            }
            .into()
        ]
    );

    // user_id == 0 and i64::MIN previously panicked in ilog10()
    let zero_mention: Vec<tl::enums::MessageEntity> = vec![
        tl::types::MessageEntityMentionName {
            offset: 0,
            length: 1,
            user_id: 0,
        }
        .into(),
        tl::types::MessageEntityMentionName {
            offset: 1,
            length: 1,
            user_id: i64::MIN,
        }
        .into(),
    ];
    let rendered = generate_markdown_message("ab", &zero_mention);
    assert!(rendered.contains("tg://user?id=0"));
    assert!(rendered.contains(&format!("tg://user?id={}", i64::MIN)));

    // Mid-surrogate offset and negative offset never panic or corrupt UTF-8.
    let bad_offsets: Vec<tl::enums::MessageEntity> = vec![
        tl::types::MessageEntityBold {
            offset: -5,
            length: 6,
        }
        .into(),
    ];
    let out = generate_markdown_message("🦀x", &bad_offsets);
    assert!(out.contains("🦀"));
}

#[test]
fn parse_keeps_lines_and_blocks_apart() {
    for (markdown, expected) in [
        ("one\ntwo", "one\ntwo"),
        ("one\\\ntwo", "one\ntwo"),
        ("# Title\ntext", "Title\n\ntext"),
        ("> one\n> two\n\nthree", "one\ntwo\n\nthree"),
        ("- a\n- b\n\nend", "- a\n- b\n\nend"),
        ("* a\n  1. b\n  2. c\n* d", "- a\n  1. b\n  2. c\n- d"),
        ("- a\n  ```\n  b\n  ```\n- c", "- a\nb\n- c"),
        ("a Vec<T> of <b>", "a Vec<T> of <b>"),
    ] {
        assert_eq!(parse_markdown_message(markdown).0, expected);
    }
}

#[test]
fn parsed_entities_are_not_longer_than_the_text() {
    let (text, entities) = parse_markdown_message("```\ncode\n```");
    assert_eq!(text, "code");
    assert_eq!(
        entities,
        [tl::types::MessageEntityPre {
            offset: 0,
            length: 4,
            language: String::new(),
        }
        .into()]
    );
    // Without the line break it would not be a code block.
    let markdown = generate_markdown_message(&text, &entities);
    assert_eq!(markdown, "```\ncode\n```\n");
    assert_eq!(parse_markdown_message(&markdown), (text, entities));

    let (text, entities) = parse_markdown_message("[a ](https://example.com)");
    assert_eq!(text, "a");
    assert_eq!(
        entities,
        [tl::types::MessageEntityTextUrl {
            offset: 0,
            length: 1,
            url: "https://example.com".to_owned(),
        }
        .into()]
    );
}

#[test]
fn escaped_spoilers_are_text() {
    let (text, entities) = parse_markdown_message(r"\||a\|| b");
    assert_eq!(text, "||a|| b");
    assert_eq!(entities, []);
}
