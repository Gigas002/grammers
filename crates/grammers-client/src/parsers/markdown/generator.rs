// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;

use grammers_tl_types as tl;

use super::super::common::MENTION_URL_PREFIX;
use super::parse_markdown_message;

/// Combine plain text and the list of formatting entities understood by Telegram into CommonMark-compliant markdown.
///
/// If the text has something that would be parsed as formatting, it's escaped, so
/// [`parse_markdown_message`] returns the same text and formatting. Quotes and blocks of code are
/// the exception, as in Markdown they are always apart from the text around them. What can't be
/// written in Markdown, like underlined text, has no formatting.
pub fn generate_markdown_message(message: &str, entities: &[tl::enums::MessageEntity]) -> String {
    let message = message.trim_end();
    let formatted = FormattedText::new(message, entities);

    // Most texts need no escaping, and they are easier to read without it.
    let markdown = formatted.generate(false);
    let (parsed, parsed_entities) = parse_markdown_message(&markdown);
    if parsed == message && FormattedText::new(&parsed, &parsed_entities) == formatted {
        markdown
    } else {
        formatted.generate(true)
    }
}

/// The formatting that Markdown has, in the order that it's nested when the text is the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Format<'a> {
    Quote,
    Pre(&'a str),
    Spoiler,
    Url(&'a str),
    Mention(i64),
    Bold,
    Italic,
    Strike,
    Code,
}

impl Format<'_> {
    fn is_block(self) -> bool {
        matches!(self, Self::Quote | Self::Pre(_))
    }

    fn is_link(self) -> bool {
        matches!(self, Self::Url(_) | Self::Mention(_))
    }

    /// If its delimiters only work depending on the characters around them.
    fn is_emphasis(self) -> bool {
        matches!(self, Self::Bold | Self::Italic | Self::Strike)
    }
}

/// Part of a text, in characters, with one format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span<'a> {
    start: usize,
    end: usize,
    format: Format<'a>,
}

/// The formats that start and end at some point of a paragraph, in the order that they are written.
#[derive(Default)]
struct Edge<'a> {
    closes: Vec<Span<'a>>,
    opens: Vec<Span<'a>>,
}

/// Text with formatting that can be nested as Markdown requires.
#[derive(Debug, PartialEq, Eq)]
struct FormattedText<'a> {
    chars: Vec<char>,
    /// Quotes and code, which don't overlap, except for code in a quote.
    blocks: Vec<Span<'a>>,
    inlines: Vec<Span<'a>>,
}

impl<'a> FormattedText<'a> {
    fn new(text: &str, entities: &'a [tl::enums::MessageEntity]) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let mut spans = spans(&chars, entities);
        spans.sort_by_key(|span| (span.start, Reverse(span.end), span.format));

        let (blocks, inlines): (Vec<_>, Vec<_>) =
            spans.into_iter().partition(|span| span.format.is_block());
        Self {
            blocks: separate_blocks(&chars, blocks),
            inlines: separate_inlines(&chars, inlines),
            chars,
        }
    }

    fn generate(&self, escape: bool) -> String {
        self.blocks(0..self.chars.len(), &self.blocks, escape)
    }

    /// Writes a part of the text that has blocks.
    fn blocks(&self, range: Range<usize>, blocks: &[Span<'a>], escape: bool) -> String {
        let mut out = String::new();
        let mut position = range.start;
        // How many line breaks the parser adds after the previous block.
        let mut line_breaks = 0;

        let mut index = 0;
        while let Some(&block) = blocks.get(index) {
            index += 1;
            let before = self.without_line_breaks(position..block.start, line_breaks, 2);
            if !before.is_empty() {
                self.paragraph(before, escape, &mut out);
                out.push_str("\n\n");
            }

            if let Format::Pre(language) = block.format {
                self.code_block(block, language, escape, &mut out);
                line_breaks = 1;
            } else {
                let inner = blocks[index..].partition_point(|inner| inner.start < block.end);
                let inner = &blocks[index..index + inner];
                index += inner.len();
                let quote = self.blocks(block.start..block.end, inner, escape);
                for line in quote.lines() {
                    out.push_str(if line.is_empty() { ">" } else { "> " });
                    out.push_str(line);
                    out.push('\n');
                }
                // Without it, the quote would continue.
                out.push('\n');
                line_breaks = 2;
            }
            position = block.end;
        }

        let last = self.without_line_breaks(position..range.end, line_breaks, 0);
        if !last.is_empty() {
            self.paragraph(last, escape, &mut out);
        } else if line_breaks == 2 {
            out.truncate(out.trim_end_matches('\n').len());
        }
        out
    }

    /// The range without as many line breaks as those at most, at the start and at the end.
    fn without_line_breaks(&self, range: Range<usize>, start: usize, end: usize) -> Range<usize> {
        let is_line_break = |c: &&char| **c == '\n';
        let chars = &self.chars[range.clone()];
        let first = chars.iter().take(start).take_while(is_line_break).count();
        let last = chars[first..].iter().rev().take(end);
        range.start + first..range.end - last.take_while(is_line_break).count()
    }

    fn code_block(&self, block: Span<'a>, language: &str, escape: bool, out: &mut String) {
        let code = &self.chars[block.start..block.end];
        let fence = "`".repeat(longest_run_of_backticks(code).max(2) + 1);
        out.push_str(&fence);
        if escape {
            escape_argument(language, out);
        } else {
            out.push_str(language);
        }
        out.push('\n');
        out.extend(code);
        out.push('\n');
        out.push_str(&fence);
        out.push('\n');
    }

    /// Writes a part of the text without blocks.
    fn paragraph(&self, range: Range<usize>, escape: bool, out: &mut String) {
        let edges = self.edges(range.clone());
        let references = if escape {
            self.references(range.clone(), &edges)
        } else {
            Vec::new()
        };

        let mut depth = 0;
        let mut position = range.start;
        loop {
            let mut code = None;
            if let Some(edge) = edges.get(&position) {
                depth = depth + edge.opens.len() - edge.closes.len();
                for span in &edge.closes {
                    match span.format {
                        Format::Url(url) => {
                            out.push_str("](");
                            if escape {
                                escape_argument(url, out);
                            } else {
                                out.push_str(url);
                            }
                            out.push(')');
                        }
                        Format::Mention(id) => {
                            let _ = write!(out, "]({MENTION_URL_PREFIX}{id})");
                        }
                        format => out.push_str(delimiter(format)),
                    }
                }
                for span in &edge.opens {
                    if span.format == Format::Code {
                        code = Some(*span);
                    }
                    out.push_str(delimiter(span.format));
                }
            }
            if position >= range.end {
                break;
            }
            if let Some(code) = code {
                inline_code(&self.chars[code.start..code.end], out);
                position = code.end;
                continue;
            }

            let c = self.chars[position];
            if !escape {
                out.push(c);
            } else if references[position - range.start] {
                push_reference(c, out);
            } else {
                if self.needs_backslash(position, &range, &edges, &references, depth > 0) {
                    out.push('\\');
                }
                out.push(c);
            }
            position += 1;
        }
    }

    /// Where the formats of a paragraph start and end. Those that would overlap are split.
    fn edges(&self, range: Range<usize>) -> BTreeMap<usize, Edge<'a>> {
        let mut spans: Vec<Span<'a>> = self
            .inlines
            .iter()
            .map(|span| Span {
                start: span.start.max(range.start),
                end: span.end.min(range.end),
                format: span.format,
            })
            .filter(|span| span.start < span.end)
            .collect();
        spans.sort_by_key(|span| (span.start, Reverse(span.end), span.format));

        let mut positions: Vec<usize> = spans.iter().flat_map(|s| [s.start, s.end]).collect();
        positions.sort_unstable();
        positions.dedup();

        let mut spans = spans.into_iter().peekable();
        let mut open = Vec::<Span<'a>>::new();
        positions
            .into_iter()
            .map(|position| {
                let mut edge = Edge::default();
                if let Some(first) = open.iter().position(|span| span.end == position) {
                    edge.closes = open.split_off(first);
                    edge.closes.reverse();
                }
                // Those that didn't end yet had to be closed because they are inside of others.
                let unfinished = edge.closes.iter().filter(|span| span.end > position);
                edge.opens.extend(unfinished);
                while let Some(span) = spans.next_if(|span| span.start == position) {
                    edge.opens.push(span);
                }
                edge.opens
                    .sort_by_key(|span| (Reverse(span.end), span.format));
                open.extend(&edge.opens);
                (position, edge)
            })
            .collect()
    }

    /// The characters of a paragraph that have to be written as references, like `&#32;`.
    ///
    /// Spaces have no effect at the start and end of lines, and formats can't start or end with them.
    /// The delimiters of some formats also need that the character outside isn't a letter if the one
    /// inside isn't either.
    fn references(&self, range: Range<usize>, edges: &BTreeMap<usize, Edge<'a>>) -> Vec<bool> {
        let chars = &self.chars[range.clone()];
        let edge = |index: usize| edges.get(&(range.start + index));
        let is_line_break = |index: usize| chars.get(index).is_none_or(|&c| c == '\n');

        let mut references: Vec<bool> = (0..chars.len())
            .map(|i| {
                let is_inner_edge = edge(i).is_some_and(|edge| !edge.opens.is_empty())
                    || edge(i + 1).is_some_and(|edge| !edge.closes.is_empty());
                match chars[i] {
                    '\r' => true,
                    '\n' => is_inner_edge || i + 1 == chars.len(),
                    c if c.is_whitespace() => {
                        is_inner_edge || i == 0 || is_line_break(i - 1) || is_line_break(i + 1)
                    }
                    _ => false,
                }
            })
            .collect();

        let is_letter = |i: usize| !chars[i].is_whitespace() && !chars[i].is_ascii_punctuation();
        let needs_reference = |spans: &[Span<'a>], outer: Option<&Span<'a>>, inner_is_word| {
            outer.is_some_and(|outer| {
                outer.format.is_emphasis()
                    && (spans.len() > 1 || outer.format == Format::Italic || !inner_is_word)
            })
        };
        for i in 1..chars.len() {
            if let Some(edge) = edge(i)
                && edge.opens.is_empty()
                && is_letter(i)
            {
                let inner_is_word = chars[i - 1].is_alphanumeric() && !references[i - 1];
                references[i] |= needs_reference(&edge.closes, edge.closes.last(), inner_is_word);
            }
        }
        for i in (1..chars.len()).rev() {
            if let Some(edge) = edge(i)
                && edge.closes.is_empty()
                && is_letter(i - 1)
            {
                let inner_is_word = chars[i].is_alphanumeric() && !references[i];
                references[i - 1] |=
                    needs_reference(&edge.opens, edge.opens.first(), inner_is_word);
            }
        }
        references
    }

    /// If the character would mean something else without a backslash before it.
    fn needs_backslash(
        &self,
        position: usize,
        range: &Range<usize>,
        edges: &BTreeMap<usize, Edge<'a>>,
        references: &[bool],
        has_format: bool,
    ) -> bool {
        let chars = &self.chars[range.clone()];
        let i = position - range.start;
        let previous = i.checked_sub(1).map(|i| chars[i]);
        let next = chars.get(i + 1).copied();
        let next_is_space = next.is_none_or(char::is_whitespace);
        let starts_line = previous.is_none_or(|c| c == '\n');
        let edge_after = edges.get(&(position + 1));

        match chars[i] {
            '\\' | '`' | '*' | '~' | '|' | '[' | ']' => true,
            // It's common inside of words, where it has no effect.
            '_' => {
                let is_word = |index: usize, c: Option<char>| {
                    c.is_some_and(char::is_alphanumeric) && !references[index]
                };
                edges.contains_key(&position)
                    || edge_after.is_some()
                    || i == 0
                    || !is_word(i - 1, previous)
                    || !is_word(i + 1, next)
            }
            '<' => next.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')),
            '&' => next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '#'),
            // An image.
            '!' => edge_after
                .is_some_and(|edge| edge.opens.first().is_some_and(|span| span.format.is_link())),
            '#' | '>' => starts_line,
            '-' | '=' => starts_line && (next_is_space || next == Some(chars[i])),
            '+' => starts_line && next_is_space,
            // The number of an item in a list.
            '.' | ')' => {
                let line = chars[..i].iter().rev().take_while(|c| **c != '\n');
                next_is_space
                    && (1..=9).contains(&line.clone().take(10).count())
                    && line.clone().all(char::is_ascii_digit)
            }
            '\n' => {
                let is_line_break =
                    |(c, is_reference): &(&char, &bool)| **c == '\n' && !**is_reference;
                let count_before = chars[..i]
                    .iter()
                    .zip(references)
                    .rev()
                    .take_while(is_line_break)
                    .take(3)
                    .count();
                let count_after = chars[i..]
                    .iter()
                    .zip(&references[i..])
                    .take_while(is_line_break)
                    .take(3)
                    .count();
                match count_before + count_after {
                    _ if count_before == i => true,
                    1 => false,
                    // They separate paragraphs, but formats can't have more than one.
                    2 => has_format,
                    _ => true,
                }
            }
            _ => false,
        }
    }
}

/// The parts of the text that have a format that exists in Markdown.
fn spans<'a>(chars: &[char], entities: &'a [tl::enums::MessageEntity]) -> Vec<Span<'a>> {
    use tl::enums::MessageEntity as ME;

    let mut length = 0;
    let offsets: Vec<i64> = chars
        .iter()
        .map(|c| {
            let offset = length;
            length += c.len_utf16() as i64;
            offset
        })
        .collect();
    let index = |offset: i64| offsets.partition_point(|&other| other < offset);

    entities
        .iter()
        .filter_map(|entity| {
            let (format, offset, length) = match entity {
                ME::Bold(e) => (Format::Bold, e.offset, e.length),
                ME::Italic(e) => (Format::Italic, e.offset, e.length),
                ME::Strike(e) => (Format::Strike, e.offset, e.length),
                ME::Spoiler(e) => (Format::Spoiler, e.offset, e.length),
                ME::Code(e) => (Format::Code, e.offset, e.length),
                ME::Pre(e) => (Format::Pre(&e.language), e.offset, e.length),
                ME::Blockquote(e) => (Format::Quote, e.offset, e.length),
                ME::TextUrl(e) => (Format::Url(&e.url), e.offset, e.length),
                ME::MentionName(e) => (Format::Mention(e.user_id), e.offset, e.length),
                _ => return None,
            };
            let start = index(offset.into());
            let end = index(i64::from(offset) + i64::from(length));
            (start < end).then_some(Span { start, end, format })
        })
        .collect()
}

/// Shortens the blocks that overlap, and removes the line breaks that they always end with.
fn separate_blocks<'a>(chars: &[char], blocks: Vec<Span<'a>>) -> Vec<Span<'a>> {
    let mut result = Vec::<Span<'a>>::with_capacity(blocks.len());
    let mut quote_end = 0;
    let mut code_end = 0;
    for mut block in blocks {
        block.start = block.start.max(code_end);
        if block.format == Format::Quote {
            block.start = block.start.max(quote_end);
            while block.start < block.end && chars[block.end - 1] == '\n' {
                block.end -= 1;
            }
        } else {
            if block.start < quote_end {
                block.end = block.end.min(quote_end);
            }
            if block.start < block.end && chars[block.end - 1] == '\n' {
                block.end -= 1;
            }
        }
        if block.start < block.end {
            let end = if block.format == Format::Quote {
                &mut quote_end
            } else {
                &mut code_end
            };
            *end = block.end;
            result.push(block);
        }
    }
    result
}

/// Joins the formats that are next to each other, and shortens those that can't be nested.
fn separate_inlines<'a>(chars: &[char], inlines: Vec<Span<'a>>) -> Vec<Span<'a>> {
    let mut joined = Vec::<Span<'a>>::with_capacity(inlines.len());
    for mut span in inlines {
        if span.format.is_link() {
            let links = joined.iter().filter(|span| span.format.is_link());
            span.start = span
                .start
                .max(links.map(|link| link.end).max().unwrap_or(0));
        } else if let Some(previous) = joined
            .iter_mut()
            .rfind(|previous| previous.format == span.format)
            && previous.end >= span.start
        {
            previous.end = previous.end.max(span.end);
            continue;
        }
        if span.start < span.end {
            joined.push(span);
        }
    }

    // Code can't have line breaks.
    let codes: Vec<Span<'a>> = joined
        .iter()
        .filter(|span| span.format == Format::Code)
        .flat_map(|code| {
            let mut start = code.start;
            chars[code.start..code.end]
                .split(|c| *c == '\n')
                .map(move |line| {
                    let end = start + line.len();
                    let line = Span {
                        start,
                        end,
                        ..*code
                    };
                    start = end + 1;
                    line
                })
        })
        .filter(|code| code.start < code.end)
        // In a link, this could be parsed as the definition of another, which isn't shown.
        .filter(|code| {
            let is_in_link = joined.iter().any(|span| {
                span.format.is_link() && span.start < code.end && code.start < span.end
            });
            !is_in_link
                || !chars[code.start..code.end]
                    .windows(2)
                    .any(|c| c == [']', ':'])
        })
        .collect();
    let code_at = |position: usize| {
        let index = codes.partition_point(|code| code.end <= position);
        codes.get(index).filter(|code| code.start < position)
    };

    // Nothing else can start or end inside of code.
    let mut result: Vec<Span<'a>> = joined
        .into_iter()
        .filter(|span| span.format != Format::Code)
        .map(|mut span| {
            span.start = code_at(span.start).map_or(span.start, |code| code.end);
            span.end = code_at(span.end).map_or(span.end, |code| code.start);
            span
        })
        .filter(|span| span.start < span.end)
        .collect();
    result.extend(codes);
    result.sort_by_key(|span| (span.start, Reverse(span.end), span.format));
    result
}

/// What a format starts with, which is the same that it ends with if it isn't a link.
fn delimiter(format: Format<'_>) -> &'static str {
    match format {
        Format::Bold => "**",
        Format::Italic => "_",
        Format::Strike => "~~",
        Format::Spoiler => "||",
        Format::Url(_) | Format::Mention(_) => "[",
        // They depend on what's inside.
        Format::Code | Format::Pre(_) | Format::Quote => "",
    }
}

fn longest_run_of_backticks(code: &[char]) -> usize {
    let runs = code.split(|c| *c != '`').map(<[char]>::len);
    runs.max().unwrap_or(0)
}

fn inline_code(code: &[char], out: &mut String) {
    let delimiter = "`".repeat(longest_run_of_backticks(code) + 1);
    let is_edge = |edge: char| code.first() == Some(&edge) || code.last() == Some(&edge);
    // One space at each side is removed when parsing, unless there's nothing else.
    let is_padded =
        code.first() == Some(&' ') && code.last() == Some(&' ') && code.iter().any(|c| *c != ' ');
    let padding = if is_edge('`') || is_padded { " " } else { "" };

    out.push_str(&delimiter);
    out.push_str(padding);
    out.extend(code);
    out.push_str(padding);
    out.push_str(&delimiter);
}

/// Writes a URL or the language of some code.
fn escape_argument(argument: &str, out: &mut String) {
    for c in argument.chars() {
        if c.is_whitespace() || c.is_control() || c == '`' {
            push_reference(c, out);
        } else {
            if matches!(c, '\\' | '(' | ')' | '<' | '>' | '&') {
                out.push('\\');
            }
            out.push(c);
        }
    }
}

fn push_reference(c: char, out: &mut String) {
    let _ = write!(out, "&#{};", u32::from(c));
}
