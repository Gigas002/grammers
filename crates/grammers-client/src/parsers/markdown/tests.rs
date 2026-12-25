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
