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
fn what_looks_like_formatting_is_escaped() {
    for (text, expected) in [
        // Nothing would change.
        ("- a_b\n- 2 * 3 & [4] <5", "- a_b\n- 2 * 3 & [4] <5"),
        ("2*3*4", "2\\*3\\*4"),
        ("_a_ b_c", "\\_a\\_ b_c"),
        ("a\n- b\n1. c\n# d\n> e", "a\n\\- b\n1\\. c\n\\# d\n\\> e"),
        ("||a||", "\\|\\|a\\|\\|"),
        ("[a](b)", "\\[a\\](b)"),
        ("`a` ~~b~~", "\\`a\\` \\~\\~b\\~\\~"),
        ("&amp; \\*", "\\&amp; \\\\\\*"),
        ("a\n\n\nb", "a\\\n\\\n\\\nb"),
        ("a\n  b", "a\n&#32; b"),
    ] {
        assert_eq!(generate_markdown_message(text, &[]), expected);
        assert_eq!(
            parse_markdown_message(expected),
            (text.to_string(), Vec::new())
        );
    }
}

#[test]
fn escaped_spoilers_are_text() {
    let (text, entities) = parse_markdown_message(r"\||a\|| b");
    assert_eq!(text, "||a|| b");
    assert_eq!(entities, []);
}

#[test]
fn quotes_and_code_are_apart_from_the_text() {
    let quote = |offset, length| {
        tl::types::MessageEntityBlockquote {
            offset,
            length,
            collapsed: false,
        }
        .into()
    };
    let code = |offset, length| {
        tl::types::MessageEntityPre {
            offset,
            length,
            language: "c".to_string(),
        }
        .into()
    };
    for (text, entities, expected, parsed_text) in [
        (
            "one\ntwo\nthree",
            vec![quote(0, 7)],
            "> one\n> two\n\nthree",
            "one\ntwo\n\nthree",
        ),
        (
            "a\nb\n\nc\nd",
            vec![quote(2, 4)],
            "a\n\n> b\n>\n> c\n\nd",
            "a\n\nb\n\nc\n\nd",
        ),
        (
            "a\nb\nc",
            vec![quote(0, 5), code(2, 1)],
            "> a\n>\n> ```c\n> b\n> ```\n> c",
            "a\n\nb\nc",
        ),
        ("```\nb", vec![code(0, 3)], "````c\n```\n````\nb", "```\nb"),
    ] {
        let markdown = generate_markdown_message(text, &entities);
        assert_eq!(markdown, expected);
        assert_eq!(parse_markdown_message(&markdown).0, parsed_text);
    }
}

/// Which formats each character has, except for line breaks, as code can't have them.
fn formats(text: &str, entities: &[tl::enums::MessageEntity]) -> Vec<(char, Vec<String>)> {
    use tl::enums::MessageEntity as ME;

    let mut offset = 0;
    text.chars()
        .map(|c| {
            let mut formats: Vec<String> = entities
                .iter()
                .filter_map(|entity| {
                    let (name, start, length) = match entity {
                        ME::Bold(e) => ("bold", e.offset, e.length),
                        ME::Italic(e) => ("italic", e.offset, e.length),
                        ME::Strike(e) => ("strike", e.offset, e.length),
                        ME::Spoiler(e) => ("spoiler", e.offset, e.length),
                        ME::Code(e) => ("code", e.offset, e.length),
                        ME::TextUrl(e) => (e.url.as_str(), e.offset, e.length),
                        ME::MentionName(e) => ("mention", e.offset, e.length),
                        ME::Pre(e) => (e.language.as_str(), e.offset, e.length),
                        ME::Blockquote(e) => ("quote", e.offset, e.length),
                        _ => panic!("unexpected {entity:?}"),
                    };
                    let is_inside = (start..start + length).contains(&offset);
                    (is_inside && !(c == '\n' && name == "code")).then(|| name.to_string())
                })
                .collect();
            formats.sort();
            formats.dedup();
            offset += c.len_utf16() as i32;
            (c, formats)
        })
        .collect()
}

/// Always the same random numbers.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn text(&mut self, length: usize) -> String {
        const PIECES: &[&str] = &[
            "a", "b", "c", " ", "\n", "1", "é", "🦀", "“", ".", ")", "(", "*", "_", "~", "`", "|",
            "[", "]", "<", ">", "!", "#", "&", "&amp;", ";", "-", "+", "=", "\\", "\"", ":", "/",
            "**", "||", "](", "\n- ", "\n\n", "    ", "\t", "\u{a0}", "1. ", "```", "<b>",
        ];
        let text: String = (0..length)
            .map(|_| PIECES[self.below(PIECES.len())])
            .collect();
        // Telegram doesn't keep them.
        text.trim().to_string()
    }

    /// An entity, as Telegram has them: links aren't inside of links, and code has nothing inside.
    fn entity(
        &mut self,
        text: &str,
        others: &[tl::enums::MessageEntity],
    ) -> Option<tl::enums::MessageEntity> {
        let offsets: Vec<i32> = text
            .chars()
            .scan(0, |offset, c| {
                *offset += c.len_utf16() as i32;
                Some(*offset - c.len_utf16() as i32)
            })
            .collect();
        let start = self.below(offsets.len());
        let end = start + 1 + self.below(offsets.len() - start);
        let offset = offsets[start];
        let end = offsets
            .get(end)
            .copied()
            .unwrap_or_else(|| telegram_string_len(text));
        let length = end - offset;

        let kind = self.below(7);
        let is_free = |other: &tl::enums::MessageEntity| {
            use tl::enums::MessageEntity as ME;
            let (is_link, is_code) = (kind == 4 || kind == 5, kind == 6);
            let (o, l) = match other {
                ME::TextUrl(e) if is_link || is_code => (e.offset, e.length),
                ME::MentionName(e) if is_link || is_code => (e.offset, e.length),
                ME::Code(e) => (e.offset, e.length),
                ME::Bold(e) if is_code => (e.offset, e.length),
                ME::Italic(e) if is_code => (e.offset, e.length),
                ME::Strike(e) if is_code => (e.offset, e.length),
                ME::Spoiler(e) if is_code => (e.offset, e.length),
                _ => return true,
            };
            let is_other_code = matches!(other, ME::Code(_));
            // Code that's next to other code can't be written apart.
            let gap = i32::from(is_code && is_other_code);
            end + gap <= o
                || o + l + gap <= offset
                || (is_code && !is_other_code && o <= offset && end <= o + l)
                || (!is_code && is_other_code && offset <= o && o + l <= end)
        };
        if !others.iter().all(is_free) {
            return None;
        }
        Some(match kind {
            0 => tl::types::MessageEntityBold { offset, length }.into(),
            1 => tl::types::MessageEntityItalic { offset, length }.into(),
            2 => tl::types::MessageEntityStrike { offset, length }.into(),
            3 => tl::types::MessageEntitySpoiler { offset, length }.into(),
            4 => {
                let url = self.text(4);
                tl::types::MessageEntityTextUrl {
                    offset,
                    length,
                    url,
                }
                .into()
            }
            5 => tl::types::MessageEntityMentionName {
                offset,
                length,
                user_id: 1,
            }
            .into(),
            _ => tl::types::MessageEntityCode { offset, length }.into(),
        })
    }
}

#[test]
fn generated_markdown_is_parsed_as_the_same() {
    let mut random = Random(1);
    for i in 0..20_000 {
        let length = 1 + i % 12;
        let text = random.text(length);
        let mut entities = Vec::new();
        for _ in 0..random.below(4) {
            if !text.is_empty() {
                entities.extend(random.entity(&text, &entities));
            }
        }

        let markdown = generate_markdown_message(&text, &entities);
        let (parsed, parsed_entities) = parse_markdown_message(&markdown);
        assert_eq!(
            formats(&parsed, &parsed_entities),
            formats(&text, &entities),
            "{text:?} with {entities:?} is {markdown:?}"
        );
    }
}

#[test]
fn code_in_links_does_not_hide_the_text() {
    let entities = [
        tl::types::MessageEntityTextUrl {
            offset: 0,
            length: 4,
            url: "c".to_string(),
        }
        .into(),
        tl::types::MessageEntityCode {
            offset: 0,
            length: 3,
        }
        .into(),
    ];
    let markdown = generate_markdown_message("a]:b", &entities);
    assert_eq!(markdown, "[a\\]:b](c)");
    // It's not code, but it's there.
    let (text, entities) = parse_markdown_message(&markdown);
    assert_eq!(text, "a]:b");
    assert_eq!(entities.len(), 1);
}
