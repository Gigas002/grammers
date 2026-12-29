// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Typed Layer 238 message entity conversion, safe UTF-16/UTF-8 offset helpers,
//! and Telegram-flavor Markdown parsing.

#![cfg(feature = "entities")]

use std::ops::Range;

use grammers_tl_types as tl;

use super::common::{MENTION_URL_PREFIX, telegram_string_len};

/// Display format flags for [`EntityKind::FormattedDate`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormattedDateFlags {
    pub relative: bool,
    pub short_time: bool,
    pub long_time: bool,
    pub short_date: bool,
    pub long_date: bool,
    pub day_of_week: bool,
}

/// Typed representation of every Layer 238 `MessageEntity` variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntityKind {
    Unknown,
    Mention,
    Hashtag,
    BotCommand,
    Url,
    Email,
    Bold,
    Italic,
    Code,
    Pre {
        language: String,
    },
    TextUrl {
        url: String,
    },
    MentionName {
        user_id: i64,
    },
    InputMentionName {
        user_id: i64,
        access_hash: i64,
    },
    Phone,
    Cashtag,
    Underline,
    Strike,
    Blockquote {
        collapsed: bool,
    },
    BankCard,
    Spoiler,
    CustomEmoji {
        document_id: i64,
    },
    FormattedDate {
        date: i32,
        flags: FormattedDateFlags,
    },
    DiffInsert,
    DiffReplace {
        old_text: String,
    },
    DiffDelete,
    TonAddress,
}

/// A formatting entity with a validated UTF-8 byte range inside its source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedEntity {
    pub range: Range<usize>,
    pub kind: EntityKind,
}

/// Convert a Telegram UTF-16 code unit offset into a safe UTF-8 byte offset inside `text`.
///
/// Negative offsets clamp to `0`; offsets past the end clamp to `text.len()`; offsets that
/// land in the middle of a UTF-16 surrogate pair snap down to the start of that character so
/// the returned index is always a valid UTF-8 char boundary.
pub fn utf16_offset_to_utf8(text: &str, utf16_offset: i32) -> usize {
    if utf16_offset <= 0 {
        return 0;
    }
    let target = utf16_offset as usize;
    let mut utf16_pos = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if utf16_pos >= target {
            return byte_idx;
        }
        let next = utf16_pos + ch.len_utf16();
        if next > target {
            // Landed inside a surrogate pair: snap safely to the character boundary.
            return byte_idx;
        }
        utf16_pos = next;
    }
    text.len()
}

/// Convert a Telegram UTF-16 `(offset, length)` pair into a valid non-empty UTF-8 byte range.
///
/// Returns `None` if `length <= 0` or the clamped range is empty. If `offset + length` lands in
/// the middle of a UTF-16 surrogate pair, the end snaps up to include the full character.
pub fn utf16_range_to_utf8(text: &str, offset: i32, length: i32) -> Option<Range<usize>> {
    if length <= 0 {
        return None;
    }
    let start_u16 = offset.max(0) as usize;
    let end_u16 = start_u16.saturating_add(length as usize);

    let mut utf16_pos = 0usize;
    let mut start_byte = None;
    let mut end_byte = None;

    for (byte_idx, ch) in text.char_indices() {
        let next_u16 = utf16_pos + ch.len_utf16();
        if start_byte.is_none() && (utf16_pos >= start_u16 || next_u16 > start_u16) {
            start_byte = Some(byte_idx);
        }
        if end_byte.is_none() && next_u16 >= end_u16 {
            end_byte = Some(if utf16_pos >= end_u16 {
                byte_idx
            } else {
                byte_idx + ch.len_utf8()
            });
            break;
        }
        utf16_pos = next_u16;
    }

    let start = start_byte.unwrap_or(text.len());
    let end = end_byte.unwrap_or(text.len());
    (start < end).then_some(start..end)
}

/// Convert a UTF-8 byte offset inside `text` to a Telegram UTF-16 code unit offset.
///
/// If `byte_offset` is past `text.len()` it clamps to the end; if it lands inside a multi-byte
/// UTF-8 character it snaps down to the character start.
pub fn utf8_offset_to_utf16(text: &str, byte_offset: usize) -> i32 {
    let clamped = byte_offset.min(text.len());
    let mut utf16_pos = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if byte_idx >= clamped {
            break;
        }
        let next_byte = byte_idx + ch.len_utf8();
        if next_byte > clamped {
            break;
        }
        utf16_pos += ch.len_utf16();
    }
    i32::try_from(utf16_pos).unwrap_or(i32::MAX)
}

/// Decode raw Telegram [`tl::enums::MessageEntity`] values into validated UTF-8 [`TypedEntity`]s.
///
/// Entities with invalid, empty, or out-of-bounds spans are safely skipped without panicking.
pub fn decode_entities(text: &str, entities: &[tl::enums::MessageEntity]) -> Vec<TypedEntity> {
    use tl::enums::MessageEntity as ME;

    let mut out = Vec::with_capacity(entities.len());
    for entity in entities {
        let (offset, length, kind) = match entity {
            ME::Unknown(e) => (e.offset, e.length, EntityKind::Unknown),
            ME::Mention(e) => (e.offset, e.length, EntityKind::Mention),
            ME::Hashtag(e) => (e.offset, e.length, EntityKind::Hashtag),
            ME::BotCommand(e) => (e.offset, e.length, EntityKind::BotCommand),
            ME::Url(e) => (e.offset, e.length, EntityKind::Url),
            ME::Email(e) => (e.offset, e.length, EntityKind::Email),
            ME::Bold(e) => (e.offset, e.length, EntityKind::Bold),
            ME::Italic(e) => (e.offset, e.length, EntityKind::Italic),
            ME::Code(e) => (e.offset, e.length, EntityKind::Code),
            ME::Pre(e) => (
                e.offset,
                e.length,
                EntityKind::Pre {
                    language: e.language.clone(),
                },
            ),
            ME::TextUrl(e) => (
                e.offset,
                e.length,
                EntityKind::TextUrl { url: e.url.clone() },
            ),
            ME::MentionName(e) => (
                e.offset,
                e.length,
                EntityKind::MentionName { user_id: e.user_id },
            ),
            ME::InputMessageEntityMentionName(e) => {
                let (user_id, access_hash) = match &e.user_id {
                    tl::enums::InputUser::User(u) => (u.user_id, u.access_hash),
                    tl::enums::InputUser::FromMessage(u) => (u.user_id, 0),
                    tl::enums::InputUser::Empty | tl::enums::InputUser::UserSelf => (0, 0),
                };
                (
                    e.offset,
                    e.length,
                    EntityKind::InputMentionName {
                        user_id,
                        access_hash,
                    },
                )
            }
            ME::Phone(e) => (e.offset, e.length, EntityKind::Phone),
            ME::Cashtag(e) => (e.offset, e.length, EntityKind::Cashtag),
            ME::Underline(e) => (e.offset, e.length, EntityKind::Underline),
            ME::Strike(e) => (e.offset, e.length, EntityKind::Strike),
            ME::Blockquote(e) => (
                e.offset,
                e.length,
                EntityKind::Blockquote {
                    collapsed: e.collapsed,
                },
            ),
            ME::BankCard(e) => (e.offset, e.length, EntityKind::BankCard),
            ME::Spoiler(e) => (e.offset, e.length, EntityKind::Spoiler),
            ME::CustomEmoji(e) => (
                e.offset,
                e.length,
                EntityKind::CustomEmoji {
                    document_id: e.document_id,
                },
            ),
            ME::FormattedDate(e) => (
                e.offset,
                e.length,
                EntityKind::FormattedDate {
                    date: e.date,
                    flags: FormattedDateFlags {
                        relative: e.relative,
                        short_time: e.short_time,
                        long_time: e.long_time,
                        short_date: e.short_date,
                        long_date: e.long_date,
                        day_of_week: e.day_of_week,
                    },
                },
            ),
            ME::DiffInsert(e) => (e.offset, e.length, EntityKind::DiffInsert),
            ME::DiffReplace(e) => (
                e.offset,
                e.length,
                EntityKind::DiffReplace {
                    old_text: e.old_text.clone(),
                },
            ),
            ME::DiffDelete(e) => (e.offset, e.length, EntityKind::DiffDelete),
            ME::TonAddress(e) => (e.offset, e.length, EntityKind::TonAddress),
        };

        if let Some(range) = utf16_range_to_utf8(text, offset, length) {
            out.push(TypedEntity { range, kind });
        }
    }
    out
}

/// Encode [`TypedEntity`] values into raw Telegram [`tl::enums::MessageEntity`] values
/// with UTF-16 `offset` and `length`.
///
/// Entities with empty or inverted ranges are skipped without panicking.
pub fn encode_entities(text: &str, entities: &[TypedEntity]) -> Vec<tl::enums::MessageEntity> {
    let mut out = Vec::with_capacity(entities.len());
    for entity in entities {
        if entity.range.start >= entity.range.end || entity.range.start >= text.len() {
            continue;
        }
        let offset = utf8_offset_to_utf16(text, entity.range.start);
        let end = utf8_offset_to_utf16(text, entity.range.end);
        let length = end - offset;
        if length <= 0 {
            continue;
        }

        let raw: tl::enums::MessageEntity = match &entity.kind {
            EntityKind::Unknown => tl::types::MessageEntityUnknown { offset, length }.into(),
            EntityKind::Mention => tl::types::MessageEntityMention { offset, length }.into(),
            EntityKind::Hashtag => tl::types::MessageEntityHashtag { offset, length }.into(),
            EntityKind::BotCommand => tl::types::MessageEntityBotCommand { offset, length }.into(),
            EntityKind::Url => tl::types::MessageEntityUrl { offset, length }.into(),
            EntityKind::Email => tl::types::MessageEntityEmail { offset, length }.into(),
            EntityKind::Bold => tl::types::MessageEntityBold { offset, length }.into(),
            EntityKind::Italic => tl::types::MessageEntityItalic { offset, length }.into(),
            EntityKind::Code => tl::types::MessageEntityCode { offset, length }.into(),
            EntityKind::Pre { language } => tl::types::MessageEntityPre {
                offset,
                length,
                language: language.clone(),
            }
            .into(),
            EntityKind::TextUrl { url } => tl::types::MessageEntityTextUrl {
                offset,
                length,
                url: url.clone(),
            }
            .into(),
            EntityKind::MentionName { user_id } => tl::types::MessageEntityMentionName {
                offset,
                length,
                user_id: *user_id,
            }
            .into(),
            EntityKind::InputMentionName {
                user_id,
                access_hash,
            } => tl::types::InputMessageEntityMentionName {
                offset,
                length,
                user_id: tl::types::InputUser {
                    user_id: *user_id,
                    access_hash: *access_hash,
                }
                .into(),
            }
            .into(),
            EntityKind::Phone => tl::types::MessageEntityPhone { offset, length }.into(),
            EntityKind::Cashtag => tl::types::MessageEntityCashtag { offset, length }.into(),
            EntityKind::Underline => tl::types::MessageEntityUnderline { offset, length }.into(),
            EntityKind::Strike => tl::types::MessageEntityStrike { offset, length }.into(),
            EntityKind::Blockquote { collapsed } => tl::types::MessageEntityBlockquote {
                offset,
                length,
                collapsed: *collapsed,
            }
            .into(),
            EntityKind::BankCard => tl::types::MessageEntityBankCard { offset, length }.into(),
            EntityKind::Spoiler => tl::types::MessageEntitySpoiler { offset, length }.into(),
            EntityKind::CustomEmoji { document_id } => tl::types::MessageEntityCustomEmoji {
                offset,
                length,
                document_id: *document_id,
            }
            .into(),
            EntityKind::FormattedDate { date, flags } => tl::types::MessageEntityFormattedDate {
                offset,
                length,
                date: *date,
                relative: flags.relative,
                short_time: flags.short_time,
                long_time: flags.long_time,
                short_date: flags.short_date,
                long_date: flags.long_date,
                day_of_week: flags.day_of_week,
            }
            .into(),
            EntityKind::DiffInsert => tl::types::MessageEntityDiffInsert { offset, length }.into(),
            EntityKind::DiffReplace { old_text } => tl::types::MessageEntityDiffReplace {
                offset,
                length,
                old_text: old_text.clone(),
            }
            .into(),
            EntityKind::DiffDelete => tl::types::MessageEntityDiffDelete { offset, length }.into(),
            EntityKind::TonAddress => tl::types::MessageEntityTonAddress { offset, length }.into(),
        };
        out.push(raw);
    }
    out
}

/// Parse Telegram-flavor Markdown into plain text and Layer 238 [`tl::enums::MessageEntity`] values.
///
/// Matches Telegram Desktop / TDLib inline syntax while preserving single newlines verbatim:
/// - `**bold**` -> Bold
/// - `__italic__` -> Italic
/// - `~~strike~~` -> Strike
/// - `||spoiler||` -> Spoiler
/// - `` `code` `` -> Code
/// - ```` ```lang\ncode\n``` ```` -> Pre
/// - `[label](url)` -> TextUrl (or MentionName when `url` is `tg://user?id=<i64>`)
/// - `> quote` (consecutive quoted lines) -> Blockquote
/// - Backslash escapes (`\*`, `\_`, `\~`, `\|`, `` \` ``, `\[`, `\]`, `\\`, `\>`)
///
/// Unclosed or malformed delimiters are preserved literally; this function never panics.
pub fn parse_telegram_markdown(input: &str) -> (String, Vec<tl::enums::MessageEntity>) {
    let mut text = String::with_capacity(input.len());
    let mut entities = Vec::new();
    let mut utf16_offset = 0i32;

    // Split line-by-line only to detect consecutive `> ` blockquote blocks without eating
    // newlines or breaking fenced code blocks.
    let mut pos = 0usize;
    let bytes = input.as_bytes();
    let mut quote_start: Option<i32> = None;

    while pos < bytes.len() {
        let rest = &input[pos..];

        // Fenced code block ```lang\n...\n```
        if rest.starts_with("```")
            && let Some((consumed, lang, body)) = parse_fenced_code(rest)
        {
            finish_quote(&mut quote_start, utf16_offset, &mut entities);
            let len = telegram_string_len(body);
            if len > 0 {
                entities.push(
                    tl::types::MessageEntityPre {
                        offset: utf16_offset,
                        length: len,
                        language: lang.to_string(),
                    }
                    .into(),
                );
                text.push_str(body);
                utf16_offset += len;
            }
            pos += consumed;
            continue;
        }

        // Line-based processing to catch `> ` blockquotes while preserving exact newlines.
        let line_end = rest.find('\n').map_or(rest.len(), |i| i + 1);
        let line_with_nl = &rest[..line_end];
        let (line, has_nl) = match line_with_nl.strip_suffix('\n') {
            Some(l) => (l, true),
            None => (line_with_nl, false),
        };

        if let Some(quoted) = line
            .strip_prefix("> ")
            .or_else(|| (line == ">").then_some(""))
        {
            if quote_start.is_none() {
                quote_start = Some(utf16_offset);
            }
            parse_inline(0, quoted, &mut text, &mut entities, &mut utf16_offset);
            if has_nl {
                // Keep newline inside blockquote only if the next line is also a quote.
                let next_rest = &input[pos + line_end..];
                let next_is_quote =
                    next_rest.starts_with("> ") || next_rest == ">" || next_rest.starts_with(">\n");
                if next_is_quote {
                    text.push('\n');
                    utf16_offset += 1;
                } else {
                    finish_quote(&mut quote_start, utf16_offset, &mut entities);
                    text.push('\n');
                    utf16_offset += 1;
                }
            }
        } else {
            finish_quote(&mut quote_start, utf16_offset, &mut entities);
            parse_inline(0, line_with_nl, &mut text, &mut entities, &mut utf16_offset);
        }

        pos += line_end;
    }

    finish_quote(&mut quote_start, utf16_offset, &mut entities);
    (text, entities)
}

fn finish_quote(
    quote_start: &mut Option<i32>,
    utf16_offset: i32,
    entities: &mut Vec<tl::enums::MessageEntity>,
) {
    if let Some(start) = quote_start.take() {
        let length = utf16_offset - start;
        if length > 0 {
            entities.push(
                tl::types::MessageEntityBlockquote {
                    offset: start,
                    length,
                    collapsed: false,
                }
                .into(),
            );
        }
    }
}

fn parse_fenced_code(rest: &str) -> Option<(usize, &str, &str)> {
    let after_open = rest.strip_prefix("```")?;
    let close_rel = after_open.find("```")?;
    let inner = &after_open[..close_rel];
    let consumed = 3 + close_rel + 3;

    let (lang, body) = match inner.find('\n') {
        Some(nl) => {
            let first_line = inner[..nl].trim();
            if first_line.chars().all(|c| !c.is_whitespace()) {
                (first_line, &inner[nl + 1..])
            } else {
                ("", inner)
            }
        }
        None => ("", inner),
    };
    let body = body.strip_suffix('\n').unwrap_or(body);
    Some((consumed, lang, body))
}

/// How many entities can be inside each other before the rest are kept as text.
const MAX_NESTING: usize = 32;

fn parse_inline(
    nesting: usize,
    input: &str,
    text: &mut String,
    entities: &mut Vec<tl::enums::MessageEntity>,
    utf16_offset: &mut i32,
) {
    let mut pos = 0usize;
    let bytes = input.as_bytes();

    while pos < bytes.len() {
        let rest = &input[pos..];

        // Backslash escape for formatting characters
        if rest.starts_with('\\') && rest.len() > 1 {
            let mut chars = rest[1..].chars();
            if let Some(escaped) = chars.next()
                && matches!(
                    escaped,
                    '*' | '_' | '~' | '|' | '`' | '[' | ']' | '(' | ')' | '\\' | '>'
                )
            {
                text.push(escaped);
                *utf16_offset += escaped.len_utf16() as i32;
                pos += 1 + escaped.len_utf8();
                continue;
            }
        }

        // Inline fenced code (when appearing mid-line)
        if rest.starts_with("```")
            && let Some((consumed, lang, body)) = parse_fenced_code(rest)
        {
            let len = telegram_string_len(body);
            if len > 0 {
                entities.push(
                    tl::types::MessageEntityPre {
                        offset: *utf16_offset,
                        length: len,
                        language: lang.to_string(),
                    }
                    .into(),
                );
                text.push_str(body);
                *utf16_offset += len;
            }
            pos += consumed;
            continue;
        }

        // Inline `code`
        if let Some(after_tick) = rest.strip_prefix('`')
            && let Some(close) = after_tick.find('`')
        {
            let code = &after_tick[..close];
            if !code.is_empty() {
                let len = telegram_string_len(code);
                entities.push(
                    tl::types::MessageEntityCode {
                        offset: *utf16_offset,
                        length: len,
                    }
                    .into(),
                );
                text.push_str(code);
                *utf16_offset += len;
                pos += 1 + close + 1;
                continue;
            }
        }

        // Double-character paired delimiters: **bold**, __italic__, ~~strike~~, ||spoiler||
        if nesting < MAX_NESTING
            && let Some((delim, make_entity)) = match_inline_delimiter(rest)
            && let Some(close) = find_closing_delimiter(&rest[delim.len()..], delim)
        {
            let inner = &rest[delim.len()..delim.len() + close];
            if !inner.is_empty() {
                let start = *utf16_offset;
                let idx = entities.len();
                entities.push(make_entity(start, 0));
                parse_inline(nesting + 1, inner, text, entities, utf16_offset);
                let len = *utf16_offset - start;
                if len > 0 {
                    entities[idx] = make_entity(start, len);
                } else {
                    entities.remove(idx);
                }
                pos += delim.len() + close + delim.len();
                continue;
            }
        }

        // [label](url)
        if nesting < MAX_NESTING
            && rest.starts_with('[')
            && let Some((label, url, consumed)) = parse_markdown_link(rest)
            && !label.is_empty()
        {
            let start = *utf16_offset;
            let idx = entities.len();
            let make_link = |offset: i32, length: i32| -> tl::enums::MessageEntity {
                if let Some(id_str) = url.strip_prefix(MENTION_URL_PREFIX)
                    && let Ok(user_id) = id_str.parse::<i64>()
                {
                    tl::types::MessageEntityMentionName {
                        offset,
                        length,
                        user_id,
                    }
                    .into()
                } else {
                    tl::types::MessageEntityTextUrl {
                        offset,
                        length,
                        url: url.to_string(),
                    }
                    .into()
                }
            };
            entities.push(make_link(start, 0));
            parse_inline(nesting + 1, label, text, entities, utf16_offset);
            let len = *utf16_offset - start;
            if len > 0 {
                entities[idx] = make_link(start, len);
            } else {
                entities.remove(idx);
            }
            pos += consumed;
            continue;
        }

        // Plain character
        let ch = rest.chars().next().expect("pos < bytes.len()");
        text.push(ch);
        *utf16_offset += ch.len_utf16() as i32;
        pos += ch.len_utf8();
    }
}

type EntityCtor = fn(i32, i32) -> tl::enums::MessageEntity;

fn match_inline_delimiter(rest: &str) -> Option<(&'static str, EntityCtor)> {
    if rest.starts_with("**") {
        Some(("**", |offset, length| {
            tl::types::MessageEntityBold { offset, length }.into()
        }))
    } else if rest.starts_with("__") {
        Some(("__", |offset, length| {
            tl::types::MessageEntityItalic { offset, length }.into()
        }))
    } else if rest.starts_with("~~") {
        Some(("~~", |offset, length| {
            tl::types::MessageEntityStrike { offset, length }.into()
        }))
    } else if rest.starts_with("||") {
        Some(("||", |offset, length| {
            tl::types::MessageEntitySpoiler { offset, length }.into()
        }))
    } else {
        None
    }
}

fn find_closing_delimiter(s: &str, delim: &str) -> Option<usize> {
    let mut i = 0usize;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        let rest = &s[i..];
        if rest.starts_with('\\') && rest.len() > 1 {
            let escaped = rest[1..].chars().next()?;
            i += 1 + escaped.len_utf8();
            continue;
        }
        if rest.starts_with('`')
            && let Some(end_tick) = rest[1..].find('`')
        {
            i += 1 + end_tick + 1;
            continue;
        }
        if rest.starts_with(delim) {
            return Some(i);
        }
        let ch = rest.chars().next()?;
        i += ch.len_utf8();
    }
    None
}

fn parse_markdown_link(rest: &str) -> Option<(&str, &str, usize)> {
    let after_open = rest.strip_prefix('[')?;
    let mut i = 0usize;
    let mut bracket_depth = 0usize;
    let mut close_bracket = None;

    while i < after_open.len() {
        let s = &after_open[i..];
        if s.starts_with('\\') && s.len() > 1 {
            let ch = s[1..].chars().next()?;
            i += 1 + ch.len_utf8();
            continue;
        }
        let ch = s.chars().next()?;
        if ch == '[' {
            bracket_depth += 1;
        } else if ch == ']' {
            if bracket_depth == 0 {
                close_bracket = Some(i);
                break;
            }
            bracket_depth -= 1;
        }
        i += ch.len_utf8();
    }

    let close_bracket = close_bracket?;
    let label = &after_open[..close_bracket];
    let after_label = &after_open[close_bracket + 1..];
    let after_paren = after_label.strip_prefix('(')?;

    let mut j = 0usize;
    let mut paren_depth = 0usize;
    let mut close_paren = None;
    while j < after_paren.len() {
        let ch = after_paren[j..].chars().next()?;
        if ch == '(' {
            paren_depth += 1;
        } else if ch == ')' {
            if paren_depth == 0 {
                close_paren = Some(j);
                break;
            }
            paren_depth -= 1;
        }
        j += ch.len_utf8();
    }

    let close_paren = close_paren?;
    let url = &after_paren[..close_paren];
    let consumed = 1 + close_bracket + 1 + 1 + close_paren + 1;
    Some((label, url, consumed))
}

#[cfg(test)]
mod tests;
