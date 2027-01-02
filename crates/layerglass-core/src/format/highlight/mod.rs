//! Tokenizes file text for syntax highlighting. The UI can color keys, strings, numbers, comments,
//! keywords, headings, and links without its own parsers. Each language module returns byte ranges
//! in the full text. This module converts them to line numbers and UTF-16 columns using the same
//! algorithm as full-file annotations.
//!
//! Users often open unfinished files. The lexers extend incomplete strings and comments to the end
//! of the line or file and skip unrecognized characters. Each lexer moves only forward, so
//! processing time grows linearly with text length and even a 4 MiB file is fast to highlight.
//!
//! `Scan::read_file` calls `tokens` after masking secrets so positions match the displayed text.
//! The result contains only positions and kinds, never the text itself.

/// Tokenizes JavaScript and TypeScript.
mod javascript;
/// Tokenizes JSON.
mod json;
/// Handles strings and numbers with similar syntax across languages.
mod literals;
pub(crate) use literals::string_end;
/// Tokenizes Markdown and delegates front matter to the YAML lexer.
mod markdown;
/// Tokenizes Python.
mod python;
/// Tokenizes shell scripts.
mod shell;
/// Tokenizes TOML.
mod toml;
/// Tokenizes YAML, including Markdown front matter.
mod yaml;

use crate::format::position::{count, utf16};
use crate::model::{Lang, Token, TokenKind};

/// A span identified by the lexer, with its byte range in the full text and its kind. A span can
/// cover several lines, as in a multiline block comment. `tokens` splits it into one span per line.
struct Span {
    /// The starting byte offset.
    start: usize,
    /// The exclusive ending byte offset.
    end: usize,
    kind: TokenKind,
}

/// Returns syntax highlighting for the source language `lang` and the masked display text `text`.
/// Spans are sorted by line and column, stay on one line, and never overlap. Plain text has no
/// syntax highlighting.
pub(crate) fn tokens(lang: Lang, text: &str) -> Vec<Token> {
    let spans = match lang {
        Lang::Markdown => markdown::spans(text),
        Lang::Json | Lang::Jsonc | Lang::Json5 => json::spans(lang, text),
        Lang::Toml => toml::spans(text),
        Lang::Yaml => yaml::spans(text),
        Lang::Shell => shell::spans(text),
        Lang::Javascript => javascript::spans(text),
        Lang::Python => python::spans(text),
        Lang::Text => return Vec::new(),
    };
    by_line(text, spans)
}

/// Converts byte ranges to UI positions. Splits each span by line, then converts byte offsets to
/// UTF-16 columns within that line. Uses the same calculation as `scan/marks.rs` and splits lines
/// on `\n` as well. Trims any overlap with the preceding span so results are always sorted and
/// disjoint regardless of lexer output. Reads the text in one forward pass.
fn by_line(text: &str, mut spans: Vec<Span>) -> Vec<Token> {
    // The lexer emits spans almost in order, so sorting costs very little. A stable sort preserves
    // the order of spans that start at the same position.
    spans.sort_by_key(|s| s.start);
    let mut tokens = Vec::with_capacity(spans.len());
    // Track the current byte offset, line number starting at 0, and column within that line.
    let mut at = 0;
    let mut line = 0;
    let mut col: u32 = 0;
    for span in spans {
        // The previous span owns the bytes already visited. Start this span at the first unvisited
        // byte.
        let start = boundary(text, span.start.max(at));
        let end = boundary(text, span.end);
        if start >= end {
            continue;
        }
        // Advance to the start of the span. Each newline increments the line number and resets the
        // column.
        let gap = &text[at..start];
        match gap.rfind('\n') {
            Some(last) => {
                line += gap.bytes().filter(|&c| c == b'\n').count();
                col = utf16(&gap[last + 1..]);
            }
            None => col = col.saturating_add(utf16(gap)),
        }
        at = start;
        // Split the span one line at a time. The newline itself belongs to neither line.
        while at < end {
            let stop = text[at..end].find('\n').map_or(end, |n| at + n);
            let width = utf16(&text[at..stop]);
            if width > 0 {
                tokens.push(Token {
                    line: count(line + 1),
                    start: col,
                    end: col.saturating_add(width),
                    kind: span.kind,
                });
            }
            if stop < end {
                at = stop + 1;
                line += 1;
                col = 0;
            } else {
                at = stop;
                col = col.saturating_add(width);
            }
        }
    }
    tokens
}

/// Finds the first character boundary at or after `at`. Lexer positions normally fall on ASCII
/// characters and are already valid boundaries. If an offset lands inside a Chinese character,
/// advances past it so slicing remains safe. Clamps offsets beyond the text to its end.
fn boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// Finds the next newline from `from`, or the end of the text if none follows. Line comments and
/// unfinished strings stop here.
fn line_end(b: &[u8], from: usize) -> usize {
    b.get(from..)
        .and_then(|rest| rest.iter().position(|&c| c == b'\n'))
        .map_or(b.len(), |n| from + n)
}

/// Finds the end of a word starting at `from`. Words contain letters, digits, `_`, `$`, and
/// non-ASCII characters so Chinese names stay intact. Keywords, literals such as `true`, and
/// property names all follow this pattern.
fn word_end(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while b
        .get(i)
        .is_some_and(|&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$') || !c.is_ascii())
    {
        i += 1;
    }
    i
}

/// Finds the end of a `/* */` block comment. `from` is the position after the opening `/*`. Returns
/// the position after the closing `*/` or the end of the text if the comment is unfinished.
fn block_comment_end(b: &[u8], from: usize) -> usize {
    b.get(from..)
        .and_then(|rest| rest.windows(2).position(|w| w == b"*/"))
        .map_or(b.len(), |n| from + n + 2)
}

#[cfg(test)]
#[path = "../../../tests/unit/format/highlight.rs"]
mod tests;
