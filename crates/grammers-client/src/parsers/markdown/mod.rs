// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

#![cfg(feature = "markdown")]

use grammers_tl_types as tl;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::common::{
    MENTION_URL_PREFIX, Segment, after, before, inject_into_message, telegram_string_len,
    update_entity_len,
};

/// Parse a message containing CommonMark-flavored markdown into plain text and the list of formatting entities understood by Telegram.
///
/// Supports `**bold**`, `__strong__`, `*italics*`, `_cursive_`, `~~strike~~`, `||spoiler||`,
/// `` `code` ``, fenced code blocks, `[links](url)`, `[mentions](tg://user?id=123)`, and
/// `> blockquotes`. Malformed inputs never panic.
pub fn parse_markdown_message(message: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let mut text = String::with_capacity(message.len());
    let mut entities = Vec::new();

    let mut offset = 0;
    let length = 0;
    let mut spoiler_open = false;
    let mut in_code_block = false;

    let options = Options::ENABLE_STRIKETHROUGH;
    Parser::new_ext(message, options).for_each(|event| match event {
        // text (also scan for `||spoiler||` delimiters outside code blocks)
        Event::Text(string) => {
            if in_code_block || !string.contains("||") {
                text.push_str(&string);
                offset += telegram_string_len(&string);
            } else {
                let mut parts = string.split("||").peekable();
                while let Some(part) = parts.next() {
                    if !part.is_empty() {
                        text.push_str(part);
                        offset += telegram_string_len(part);
                    }
                    if parts.peek().is_some() {
                        if spoiler_open {
                            update_entity_len!(Spoiler(offset) in entities);
                            spoiler_open = false;
                        } else {
                            entities
                                .push(tl::types::MessageEntitySpoiler { offset, length: 0 }.into());
                            spoiler_open = true;
                        }
                    }
                }
            }
        }

        // `code`
        Event::Code(string) => {
            text.push_str(&string);
            let length = telegram_string_len(&string);
            entities.push(tl::types::MessageEntityCode { offset, length }.into());
            offset += length;
        }

        // **bold text**
        Event::Start(Tag::Strong) => {
            entities.push(tl::types::MessageEntityBold { offset, length }.into());
        }
        Event::End(TagEnd::Strong) => {
            update_entity_len!(Bold(offset) in entities);
        }

        // *italic text*
        Event::Start(Tag::Emphasis) => {
            entities.push(tl::types::MessageEntityItalic { offset, length }.into());
        }
        Event::End(TagEnd::Emphasis) => {
            update_entity_len!(Italic(offset) in entities);
        }

        // ~~strikethrough~~
        Event::Start(Tag::Strikethrough) => {
            entities.push(tl::types::MessageEntityStrike { offset, length }.into());
        }
        Event::End(TagEnd::Strikethrough) => {
            update_entity_len!(Strike(offset) in entities);
        }

        // > blockquote
        Event::Start(Tag::BlockQuote(_)) => {
            entities.push(
                tl::types::MessageEntityBlockquote {
                    offset,
                    length,
                    collapsed: false,
                }
                .into(),
            );
        }
        Event::End(TagEnd::BlockQuote(_)) => {
            let trimmed_end = telegram_string_len(text.trim_end());
            update_entity_len!(Blockquote(trimmed_end) in entities);
        }

        // [text link](https://example.com) or [user mention](tg://user?id=12345678)
        Event::Start(Tag::Link { dest_url, .. }) => {
            if let Some(id_str) = dest_url.strip_prefix(MENTION_URL_PREFIX)
                && let Ok(user_id) = id_str.parse::<i64>()
            {
                entities.push(
                    tl::types::MessageEntityMentionName {
                        offset,
                        length,
                        user_id,
                    }
                    .into(),
                );
            } else {
                entities.push(
                    tl::types::MessageEntityTextUrl {
                        offset,
                        length,
                        url: dest_url.to_string(),
                    }
                    .into(),
                );
            }
        }
        Event::End(TagEnd::Link) => {
            let is_mention = entities
                .iter()
                .rev()
                .find_map(|e| match e {
                    tl::enums::MessageEntity::MentionName(m) if m.length == 0 => Some(true),
                    tl::enums::MessageEntity::TextUrl(u) if u.length == 0 => Some(false),
                    _ => None,
                })
                .unwrap_or(false);

            if is_mention {
                update_entity_len!(MentionName(offset) in entities);
            } else {
                update_entity_len!(TextUrl(offset) in entities);
            }
        }

        // ```lang\npre```
        Event::Start(Tag::CodeBlock(kind)) => {
            in_code_block = true;
            let lang = match kind {
                CodeBlockKind::Indented => "".to_string(),
                CodeBlockKind::Fenced(lang) => lang.to_string(),
            };

            entities.push(
                tl::types::MessageEntityPre {
                    offset,
                    length,
                    language: lang,
                }
                .into(),
            );
        }
        Event::End(TagEnd::CodeBlock) => {
            in_code_block = false;
            update_entity_len!(Pre(offset) in entities);
        }
        // "\\\n"
        Event::HardBreak => {
            text.push('\n');
            offset += 1;
        }
        // "\n\n"
        Event::End(TagEnd::Paragraph) => {
            text.push_str("\n\n");
            offset += 2;
        }
        _ => {}
    });

    // Drop any unclosed spoiler marker (length == 0)
    if spoiler_open {
        entities.retain(|e| !matches!(e, tl::enums::MessageEntity::Spoiler(s) if s.length == 0));
    }

    text.truncate(text.trim_end().len());
    (text, entities)
}

/// Combine plain text and the list of formatting entities understood by Telegram into CommonMark-compliant markdown.
pub fn generate_markdown_message(message: &str, entities: &[tl::enums::MessageEntity]) -> String {
    use tl::enums::MessageEntity as ME;

    let mut insertions = Vec::with_capacity(
        entities
            .iter()
            .map(|entity| match entity {
                ME::Bold(_) | ME::Italic(_) | ME::Code(_) | ME::Strike(_) | ME::Spoiler(_) => 2,
                ME::Blockquote(_) => 1,
                ME::Pre(e) => {
                    if e.language.is_empty() {
                        2
                    } else {
                        4
                    }
                }
                ME::TextUrl(_) | ME::MentionName(_) => 4,
                _ => 0,
            })
            .sum(),
    );

    entities
        .iter()
        .enumerate()
        .for_each(|(i, entity)| match entity {
            ME::Unknown(_) => {}
            ME::Mention(_) => {}
            ME::Hashtag(_) => {}
            ME::BotCommand(_) => {}
            ME::Url(_) => {}
            ME::Email(_) => {}
            ME::Bold(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("**")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("**")));
            }
            ME::Italic(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("_")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("_")));
            }
            ME::Code(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("`")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("`")));
            }
            ME::Pre(e) => {
                if e.language.is_empty() {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("```\n")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("```\n")));
                } else {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("```")));
                    insertions.push((before(i, 1, e.offset), Segment::String(&e.language)));
                    insertions.push((before(i, 2, e.offset), Segment::Fixed("\n")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("```\n")));
                }
            }
            ME::TextUrl(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("[")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("](")));
                insertions.push((after(i, 1, e.offset + e.length), Segment::String(&e.url)));
                insertions.push((after(i, 2, e.offset + e.length), Segment::Fixed(")")));
            }
            ME::MentionName(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("[")));
                insertions.push((
                    after(i, 0, e.offset + e.length),
                    Segment::Fixed("](tg://user?id="),
                ));
                insertions.push((after(i, 1, e.offset + e.length), Segment::Number(e.user_id)));
                insertions.push((after(i, 2, e.offset + e.length), Segment::Fixed(")")));
            }
            ME::InputMessageEntityMentionName(_) => {}
            ME::Phone(_) => {}
            ME::Cashtag(_) => {}
            ME::Underline(_) => {}
            ME::Strike(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("~~")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("~~")));
            }
            ME::Blockquote(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("> ")));
            }
            ME::BankCard(_) => {}
            ME::Spoiler(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("||")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("||")));
            }
            ME::CustomEmoji(_) => {}
            ME::FormattedDate(_) => {}
            ME::DiffInsert(_) => {}
            ME::DiffReplace(_) => {}
            ME::DiffDelete(_) => {}
            ME::TonAddress(_) => {}
        });

    inject_into_message(message, insertions)
}

#[cfg(test)]
mod tests;
