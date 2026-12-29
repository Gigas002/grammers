// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

#![cfg(feature = "html")]

use std::cell::Cell;

use grammers_tl_types as tl;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer,
};
use html5ever::{Attribute, local_name as tag};
use jiff::fmt::temporal::DateTimeParser;
use jiff::{Timestamp, tz};

use super::common::{
    MENTION_URL_PREFIX, Segment, after, before, escape_html, inject_into_message,
    telegram_string_len, update_entity_len,
};

const CODE_LANG_PREFIX: &str = "language-";

/// Parse a message containing HTML tags into plain text and the list of formatting entities understood by Telegram.
///
/// This is not the same as the HTML understood by Telegram's HTTP Bot API.
pub fn parse_html_message(message: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    struct Sink {
        text: Cell<String>,
        entities: Cell<Vec<tl::enums::MessageEntity>>,
        offset: Cell<i32>,
    }

    impl TokenSink for Sink {
        type Handle = ();

        fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
            let mut text = self.text.take();
            let mut entities = self.entities.take();
            let mut offset = self.offset.get();

            let length = 0;

            match token {
                Token::TagToken(Tag {
                    kind: TagKind::StartTag,
                    name,
                    self_closing: _,
                    attrs,
                    had_duplicate_attributes: _,
                }) => match name {
                    n if n == tag!("b") || n == tag!("strong") => {
                        entities.push(tl::types::MessageEntityBold { offset, length }.into());
                    }
                    n if n == tag!("i") || n == tag!("em") => {
                        entities.push(tl::types::MessageEntityItalic { offset, length }.into());
                    }
                    n if n == tag!("s") || n == tag!("del") || n == tag!("strike") => {
                        entities.push(tl::types::MessageEntityStrike { offset, length }.into());
                    }
                    n if n == tag!("u") || n == tag!("ins") => {
                        entities.push(tl::types::MessageEntityUnderline { offset, length }.into());
                    }
                    tag!("blockquote") => {
                        let collapsed = attrs.into_iter().any(|a| &a.name.local == "expandable");

                        entities.push(
                            tl::types::MessageEntityBlockquote {
                                offset,
                                length,
                                collapsed,
                            }
                            .into(),
                        );
                    }
                    n if n == tag!("details") || &*n == "tg-spoiler" => {
                        entities.push(tl::types::MessageEntitySpoiler { offset, length }.into());
                    }
                    n if &*n == "tg-emoji" => {
                        if let Some(doc_id) = attrs
                            .into_iter()
                            .find(|a| &*a.name.local == "emoji-id")
                            .and_then(|a| a.value.parse::<i64>().ok())
                        {
                            entities.push(
                                tl::types::MessageEntityCustomEmoji {
                                    offset,
                                    length,
                                    document_id: doc_id,
                                }
                                .into(),
                            );
                        }
                    }
                    tag!("code") => {
                        match entities.iter_mut().next_back() {
                            // If the previous tag is an open `<pre>`, don't add `<code>`;
                            // we most likely want to indicate `class="language-foo"`.
                            Some(tl::enums::MessageEntity::Pre(e)) if e.length == 0 => {
                                e.language = attrs
                                    .into_iter()
                                    .find(|a| {
                                        a.name.local == tag!("class")
                                            && a.value.starts_with(CODE_LANG_PREFIX)
                                    })
                                    .map(|a| a.value[CODE_LANG_PREFIX.len()..].to_string())
                                    .unwrap_or_else(|| "".to_string());
                            }
                            _ => {
                                entities
                                    .push(tl::types::MessageEntityCode { offset, length }.into());
                            }
                        }
                    }
                    tag!("pre") => {
                        entities.push(
                            tl::types::MessageEntityPre {
                                offset,
                                length,
                                language: "".to_string(),
                            }
                            .into(),
                        );
                    }
                    tag!("a") => {
                        let url = attrs
                            .into_iter()
                            .find(|a| a.name.local == tag!("href"))
                            .map(|a| a.value.to_string())
                            .unwrap_or_else(|| "".to_string());

                        if let Some(id_str) = url.strip_prefix(MENTION_URL_PREFIX)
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
                                    url,
                                }
                                .into(),
                            );
                        }
                    }
                    tag!("time") => {
                        if let Some(entity) = parse_time_tag(offset, length, &attrs) {
                            entities.push(entity.into());
                        }
                    }
                    _ => {}
                },
                Token::TagToken(Tag {
                    kind: TagKind::EndTag,
                    name,
                    self_closing: _,
                    attrs: _,
                    had_duplicate_attributes: _,
                }) => match name {
                    n if n == tag!("b") || n == tag!("strong") => {
                        update_entity_len!(Bold(offset) in entities);
                    }
                    n if n == tag!("i") || n == tag!("em") => {
                        update_entity_len!(Italic(offset) in entities);
                    }
                    n if n == tag!("s") || n == tag!("del") || n == tag!("strike") => {
                        update_entity_len!(Strike(offset) in entities);
                    }
                    n if n == tag!("u") || n == tag!("ins") => {
                        update_entity_len!(Underline(offset) in entities);
                    }
                    tag!("blockquote") => {
                        update_entity_len!(Blockquote(offset) in entities);
                    }
                    n if n == tag!("details") || &*n == "tg-spoiler" => {
                        update_entity_len!(Spoiler(offset) in entities);
                    }
                    n if &*n == "tg-emoji" => {
                        update_entity_len!(CustomEmoji(offset) in entities);
                    }
                    tag!("code") => {
                        match entities.iter_mut().next_back() {
                            // If the previous tag is an open `<pre>`, don't update `<code>` len;
                            // we most likely want to indicate `class="language-foo"`.
                            Some(tl::enums::MessageEntity::Pre(e)) if e.length == 0 => {}
                            _ => {
                                update_entity_len!(Code(offset) in entities);
                            }
                        }
                    }
                    tag!("pre") => {
                        update_entity_len!(Pre(offset) in entities);
                    }
                    tag!("a") => {
                        let is_mention = entities
                            .iter()
                            .rev()
                            .find_map(|e| match e {
                                tl::enums::MessageEntity::MentionName(m) if m.length == 0 => {
                                    Some(true)
                                }
                                tl::enums::MessageEntity::TextUrl(u) if u.length == 0 => {
                                    Some(false)
                                }
                                _ => None,
                            })
                            .unwrap_or(false);

                        if is_mention {
                            update_entity_len!(MentionName(offset) in entities);
                        } else {
                            update_entity_len!(TextUrl(offset) in entities);
                        }
                    }
                    tag!("time") => {
                        update_entity_len!(FormattedDate(offset) in entities);
                    }
                    _ => {}
                },
                Token::CharacterTokens(string) => {
                    text.push_str(&string);
                    offset += telegram_string_len(&string);
                }
                _ => {}
            }

            self.text.replace(text);
            self.entities.replace(entities);
            self.offset.replace(offset);

            TokenSinkResult::Continue
        }
    }

    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(message).try_reinterpret().unwrap());

    let tok = Tokenizer::new(
        Sink {
            text: Cell::new(String::with_capacity(message.len())),
            entities: Cell::new(Vec::new()),
            offset: Cell::new(0),
        },
        Default::default(),
    );
    let _ = tok.feed(&input);
    tok.end();

    let Sink { text, entities, .. } = tok.sink;

    (text.take(), entities.take())
}

/// Combine plain text and the list of formatting entities understood by Telegram into HTML.
///
/// The text is escaped, so it can't add more tags than those of the entities. The scheme of the
/// URLs is not checked.
pub fn generate_html_message(message: &str, entities: &[tl::enums::MessageEntity]) -> String {
    use grammers_tl_types::enums::MessageEntity as ME;

    // Getting this wrong isn't the end of the world so the wildcard pattern is used
    // (but it would still be a shame for it to be wrong).
    let mut insertions = Vec::with_capacity(
        entities
            .iter()
            .map(|entity| match entity {
                ME::Bold(_) => 2,
                ME::Italic(_) => 2,
                ME::Code(_) => 2,
                ME::Pre(e) => {
                    if e.language.is_empty() {
                        2
                    } else {
                        4
                    }
                }
                ME::TextUrl(_) => 4,
                ME::MentionName(_) => 4,
                ME::Underline(_) => 2,
                ME::Strike(_) => 2,
                ME::Blockquote(_) => 2,
                ME::Spoiler(_) => 2,
                ME::FormattedDate(_) => 8,
                ME::CustomEmoji(_) => 4,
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
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<b>")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</b>")));
            }
            ME::Italic(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<i>")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</i>")));
            }
            ME::Code(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<code>")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</code>")));
            }
            ME::Pre(e) => {
                if e.language.is_empty() {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("<pre>")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</pre>")));
                } else {
                    insertions.push((
                        before(i, 0, e.offset),
                        Segment::Fixed("<pre><code class=\"language-"),
                    ));
                    insertions.push((before(i, 1, e.offset), Segment::Attribute(&e.language)));
                    insertions.push((before(i, 2, e.offset), Segment::Fixed("\">")));
                    insertions.push((
                        after(i, 0, e.offset + e.length),
                        Segment::Fixed("</code></pre>"),
                    ));
                }
            }
            ME::TextUrl(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<a href=\"")));
                insertions.push((before(i, 1, e.offset), Segment::Attribute(&e.url)));
                insertions.push((before(i, 2, e.offset), Segment::Fixed("\">")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</a>")));
            }
            ME::MentionName(e) => {
                insertions.push((
                    before(i, 0, e.offset),
                    Segment::Fixed("<a href=\"tg://user?id="),
                ));
                insertions.push((before(i, 1, e.offset), Segment::Number(e.user_id)));
                insertions.push((before(i, 2, e.offset), Segment::Fixed("\">")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</a>")));
            }
            ME::InputMessageEntityMentionName(_) => {}
            ME::Phone(_) => {}
            ME::Cashtag(_) => {}
            ME::Underline(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<u>")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</u>")));
            }
            ME::Strike(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<del>")));
                insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</del>")));
            }
            ME::Blockquote(e) => {
                if e.collapsed {
                    insertions.push((
                        before(i, 0, e.offset),
                        Segment::Fixed("<blockquote expandable>"),
                    ));
                } else {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("<blockquote>")));
                }
                insertions.push((
                    after(i, 0, e.offset + e.length),
                    Segment::Fixed("</blockquote>"),
                ));
            }
            ME::BankCard(_) => {}
            ME::Spoiler(e) => {
                insertions.push((before(i, 0, e.offset), Segment::Fixed("<details>")));
                insertions.push((
                    after(i, 0, e.offset + e.length),
                    Segment::Fixed("</details>"),
                ));
            }
            ME::FormattedDate(e) => {
                if let Ok(timestamp) = Timestamp::from_second(e.date as i64) {
                    insertions.push((before(i, 0, e.offset), Segment::Fixed("<time datetime=\"")));
                    insertions.push((before(i, 1, e.offset), Segment::Timestamp(timestamp)));

                    let any_format = e.relative
                        || e.day_of_week
                        || e.short_date
                        || e.long_date
                        || e.short_time
                        || e.long_time;
                    if any_format {
                        insertions
                            .push((before(i, 2, e.offset), Segment::Fixed("\" data-format=\"")));
                        if e.relative {
                            insertions.push((before(i, 3, e.offset), Segment::Fixed("r")));
                        } else {
                            if e.day_of_week {
                                insertions.push((before(i, 3, e.offset), Segment::Fixed("w")));
                            }
                            if e.short_date {
                                insertions.push((before(i, 4, e.offset), Segment::Fixed("d")));
                            } else if e.long_date {
                                insertions.push((before(i, 4, e.offset), Segment::Fixed("D")));
                            }
                            if e.short_time {
                                insertions.push((before(i, 5, e.offset), Segment::Fixed("t")));
                            } else if e.long_time {
                                insertions.push((before(i, 5, e.offset), Segment::Fixed("T")));
                            }
                        }
                    }

                    insertions.push((before(i, 6, e.offset), Segment::Fixed("\">")));
                    insertions.push((after(i, 0, e.offset + e.length), Segment::Fixed("</time>")));
                }
            }
            ME::CustomEmoji(e) => {
                insertions.push((
                    before(i, 0, e.offset),
                    Segment::Fixed("<tg-emoji emoji-id=\""),
                ));
                insertions.push((before(i, 1, e.offset), Segment::Number(e.document_id)));
                insertions.push((before(i, 2, e.offset), Segment::Fixed("\">")));
                insertions.push((
                    after(i, 0, e.offset + e.length),
                    Segment::Fixed("</tg-emoji>"),
                ));
            }
            ME::DiffInsert(_) => {}
            ME::DiffReplace(_) => {}
            ME::DiffDelete(_) => {}
            ME::TonAddress(_) => {}
        });

    inject_into_message(message, insertions, escape_html)
}

/// Parse a regular `<time>` HTML tag into a Telegram message entity.
///
/// Returns `None` if the `datetime` attribute value cannot be parsed for any reason.
fn parse_time_tag(
    offset: i32,
    length: i32,
    attrs: &[Attribute],
) -> Option<tl::types::MessageEntityFormattedDate> {
    let dt_str = attrs
        .iter()
        .find(|a| a.name.local == tag!("datetime"))
        .map(|a| a.value.to_string());

    let format = attrs
        .iter()
        .find(|a| a.name.local == *"data-format")
        .map(|a| a.value.to_string())
        .unwrap_or_else(|| "".to_string());

    if let Some(dt_str) = dt_str
        && let Some(timestamp) = parse_timestamp(&dt_str)
    {
        let tg_ts: i32 = timestamp.as_second() as i32;

        Some(create_formatted_date(offset, length, tg_ts, &format))
    } else {
        None
    }
}

/// Create a message entity for a given Unix timestamp (`date`) and format string.
///
/// The format string will be parsed and set the relevant flags on the message entity.
/// Flags will be adjusted during parsing to avoid invalid format configurations.
///
/// The order of the format parsing is significant.
/// As an example, given the format string `"rDt"`, the following steps take place:
/// 1. All flags start out disabled.
/// 2. `r` enables `relative` and disables all other flags.
/// 3. `D` disables `relative` and `short_date`, and enables `long_date`.
/// 4. `t` disables `relative`, enables `short_time`, and disables `long_time`.
fn create_formatted_date(
    offset: i32,
    length: i32,
    date: i32,
    format: &str,
) -> tl::types::MessageEntityFormattedDate {
    let mut relative = false;
    let mut short_time = false;
    let mut long_time = false;
    let mut short_date = false;
    let mut long_date = false;
    let mut day_of_week = false;

    for char in format.chars() {
        match char {
            'r' => {
                relative = true;
                short_time = false;
                long_time = false;
                short_date = false;
                long_date = false;
                day_of_week = false;
            }
            't' => {
                relative = false;
                short_time = true;
                long_time = false;
            }
            'T' => {
                relative = false;
                short_time = false;
                long_time = true;
            }
            'd' => {
                relative = false;
                short_date = true;
                long_date = false;
            }
            'D' => {
                relative = false;
                short_date = false;
                long_date = true;
            }
            'w' => {
                relative = false;
                day_of_week = true;
            }
            _ => {}
        }
    }

    tl::types::MessageEntityFormattedDate {
        offset,
        length,
        date,
        relative,
        short_time,
        long_time,
        short_date,
        long_date,
        day_of_week,
    }
}

/// Parses a string into a `Timestamp`.
///
/// If the string does not have a time zone or offset, an attempt will be made to parse it as
/// a "civil" datetime and treat it as UTC.
///
/// If parsing fails, `None` is returned.
fn parse_timestamp(s: &str) -> Option<Timestamp> {
    static PARSER: DateTimeParser = DateTimeParser::new()
        .offset_conflict(tz::OffsetConflict::AlwaysTimeZone)
        .disambiguation(tz::Disambiguation::Compatible);

    if let Ok(zdt) = PARSER.parse_zoned_datetime(s) {
        return Some(zdt.timestamp());
    }

    if let Ok(ts) = PARSER.parse_timestamp(s) {
        return Some(ts);
    }

    if let Ok(cdt) = PARSER.parse_datetime(s)
        && let Ok(cdt_utc) = cdt.in_tz("UTC")
    {
        return Some(cdt_utc.timestamp());
    }

    None
}

#[cfg(test)]
mod tests;
