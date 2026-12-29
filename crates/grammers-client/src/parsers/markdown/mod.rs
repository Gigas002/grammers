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
///
/// What Telegram has no formatting for is kept as text: line breaks, HTML, and the markers of
/// lists. Headings are only separated from what follows.
pub fn parse_markdown_message(message: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let mut text = String::with_capacity(message.len());
    let mut entities = Vec::new();

    let mut offset = 0;
    let length = 0;
    let mut spoiler_open = false;
    let mut in_code_block = false;
    // The number of the next item of every list that is open, unless they're unordered.
    let mut lists = Vec::<Option<u64>>::new();

    let options = Options::ENABLE_STRIKETHROUGH;
    let events = Parser::new_ext(message, options).into_offset_iter();
    events.for_each(|(event, range)| match event {
        // text (also scan for `||spoiler||` delimiters outside code blocks)
        Event::Text(string) => {
            // Texts are split at the characters that are escaped, which are only themselves.
            let escaped = message[..range.start].ends_with('\\')
                && string.starts_with(|c: char| c.is_ascii_punctuation());
            let (literal, string) = string.split_at(usize::from(escaped));
            text.push_str(literal);
            offset += telegram_string_len(literal);

            if in_code_block || !string.contains("||") {
                text.push_str(string);
                offset += telegram_string_len(string);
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
            offset += end_line(&mut text);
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
            offset += end_line(&mut text);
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
        // "\n" or "\\\n"
        Event::SoftBreak | Event::HardBreak => {
            text.push('\n');
            offset += 1;
        }
        // "\n\n"
        Event::End(TagEnd::Paragraph | TagEnd::Heading(_)) => {
            text.push_str("\n\n");
            offset += 2;
        }

        // <html>
        Event::Html(string) | Event::InlineHtml(string) => {
            text.push_str(&string);
            offset += telegram_string_len(&string);
        }

        // - list
        Event::Start(Tag::List(first)) => {
            offset += end_line(&mut text);
            lists.push(first);
        }
        Event::End(TagEnd::List(_)) => {
            lists.pop();
            if lists.is_empty() && text.ends_with('\n') && !text.ends_with("\n\n") {
                text.push('\n');
                offset += 1;
            }
        }
        Event::Start(Tag::Item) => {
            let indentation = "  ".repeat(lists.len().saturating_sub(1));
            let marker = match lists.last_mut() {
                Some(Some(number)) => {
                    let marker = format!("{indentation}{number}. ");
                    *number += 1;
                    marker
                }
                _ => format!("{indentation}- "),
            };
            text.push_str(&marker);
            offset += telegram_string_len(&marker);
        }
        Event::End(TagEnd::Item) => {
            offset += end_line(&mut text);
        }
        _ => {}
    });

    // Drop any unclosed spoiler marker (length == 0)
    if spoiler_open {
        entities.retain(|e| !matches!(e, tl::enums::MessageEntity::Spoiler(s) if s.length == 0));
    }

    // Entities can't be longer than the text.
    text.truncate(text.trim_end().len());
    let end = telegram_string_len(&text);
    entities.retain_mut(|entity| {
        let (offset, length) = entity_range_mut(entity);
        *length = (*length).min(end - *offset);
        *length > 0
    });
    (text, entities)
}

/// The offset and length of any of the entities that can be parsed.
fn entity_range_mut(entity: &mut tl::enums::MessageEntity) -> (&mut i32, &mut i32) {
    macro_rules! range {
        ($($kind:ident),+) => {
            match entity {
                $(tl::enums::MessageEntity::$kind(e) => (&mut e.offset, &mut e.length),)+
                _ => unreachable!("the parser does not create other entities"),
            }
        };
    }
    range!(
        Bold,
        Italic,
        Code,
        Pre,
        TextUrl,
        MentionName,
        Strike,
        Blockquote,
        Spoiler
    )
}

/// Ends the current line, and returns by how much the text grew.
fn end_line(text: &mut String) -> i32 {
    if text.is_empty() || text.ends_with('\n') {
        0
    } else {
        text.push('\n');
        1
    }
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
                // The fence must be in its own line.
                let last = i64::from(e.offset) + i64::from(e.length) - 1;
                let last = usize::try_from(last).ok();
                let ends_line = last.and_then(|last| message.encode_utf16().nth(last))
                    == Some(u16::from(b'\n'));
                let fence = if ends_line { "```\n" } else { "\n```\n" };
                if e.language.is_empty() {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("```\n")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed(fence)));
                } else {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("```")));
                    insertions.push((before(i, 1, e.offset), Segment::String(&e.language)));
                    insertions.push((before(i, 2, e.offset), Segment::Fixed("\n")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed(fence)));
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

    inject_into_message(message, insertions, |_| None)
}

#[cfg(test)]
mod tests;
