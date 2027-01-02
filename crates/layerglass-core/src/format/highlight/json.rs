//! Highlights keys, strings, numbers, and comments directly in the source of JSON and related
//! formats, even in unfinished files.
use super::literals::string_end;
use super::{Span, word_end};
use crate::{
    format::json::{comment_end, identifier, space_char},
    model::Lang,
};

use crate::model::TokenKind;

/// Returns JSON highlight spans as byte ranges in `text`.
pub(super) fn spans(lang: Lang, text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let start = i;
        let kind = match c {
            b'"' | b'\'' if c == b'"' || lang == Lang::Json5 => {
                // Stop at an unescaped newline. A backslash can continue a JSON5 string onto the
                // next line.
                i = string_end(b, i + 1, c, true, false);
                if colon_follows(text, i, lang) {
                    TokenKind::Key
                } else {
                    TokenKind::String
                }
            }
            b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => {
                i = comment_end(text, i, lang)
                    .and_then(Result::ok)
                    .unwrap_or(text.len());
                TokenKind::Comment
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' if lang == Lang::Json5 => {
                i = number_end(b, i);
                TokenKind::Number
            }
            _ if lang == Lang::Json5 => {
                let Some((_, end)) = text
                    .is_char_boundary(i)
                    .then(|| identifier(text, i))
                    .flatten()
                else {
                    i += 1;
                    continue;
                };
                i = end;
                if colon_follows(text, i, lang) {
                    TokenKind::Key
                } else {
                    match &text[start..i] {
                        "Infinity" | "NaN" => TokenKind::Number,
                        "true" | "false" | "null" => TokenKind::Keyword,
                        _ => continue,
                    }
                }
            }
            b'0'..=b'9' | b'-' if c != b'-' || b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                i = number_end(b, i);
                TokenKind::Number
            }
            c if c.is_ascii_alphabetic() => {
                i = word_end(b, i);
                // Other words are invalid in JSON. Leave them uncolored.
                if !matches!(&text[start..i], "true" | "false" | "null") {
                    continue;
                }
                TokenKind::Keyword
            }
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(Span {
            start,
            end: i,
            kind,
        });
    }
    out
}

/// Checks for a colon after a string or JSON5 identifier. Starting at `at`, skips whitespace,
/// including line breaks, and comments so a key can have its colon on the next line.
fn colon_follows(text: &str, mut at: usize, lang: Lang) -> bool {
    while let Some(c) = text[at..].chars().next() {
        if space_char(c, lang) {
            at += c.len_utf8();
        } else if let Some(Ok(end)) = comment_end(text, at, lang) {
            at = end;
        } else {
            return c == ':';
        }
    }
    false
}

/// Scans a number from `from`, which can point to a sign, digit, or decimal point. Handles
/// exponents such as `-1.5e+3` and JSON5 forms such as hex, `Infinity`, and `NaN`.
fn number_end(b: &[u8], from: usize) -> usize {
    let mut i = from + usize::from(matches!(b[from], b'+' | b'-'));
    for special in [b"Infinity".as_slice(), b"NaN"] {
        if b[i..].starts_with(special) {
            return i + special.len();
        }
    }
    if b.get(i) == Some(&b'0') && matches!(b.get(i + 1), Some(b'x' | b'X')) {
        i += 2;
        while b.get(i).is_some_and(u8::is_ascii_hexdigit) {
            i += 1;
        }
        return i;
    }
    while let Some(&c) = b.get(i) {
        match c {
            b'0'..=b'9' | b'.' | b'e' | b'E' => i += 1,
            // An exponent sign can follow `e` or `E`.
            b'+' | b'-' if matches!(b[i - 1], b'e' | b'E') => i += 1,
            _ => break,
        }
    }
    i
}

#[cfg(test)]
#[path = "../../../tests/unit/format/highlight/json.rs"]
mod tests;
