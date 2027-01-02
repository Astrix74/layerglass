//! Tokenizes TOML according to TOML 1.0 at <https://toml.io/en/v1.0.0>. Keys to the left of the
//! equals sign and `[table]` and `[[array]]` headers use the key color. Keys can have several
//! dot-separated segments, each optionally quoted. Values use the string, number, or keyword color.
//! Dates and times count as numbers. Strings include multiline forms delimited by `"""` or `'''`.
//! Comments start with `#` and run to the end of the line.
//!
//! Context determines whether a word is a key or a value, so the lexer tracks open brackets and
//! braces. A newline in an array doesn't start a key. An inline table expects a key after `{` or a
//! comma. In an unfinished file with an unclosed array, the lexer starts fresh on the next line if
//! it looks like `key = …`.

use super::literals::{string_end, triple_end};
use super::{Span, line_end, word_end};
use crate::model::TokenKind;

/// TOML allows one or two matching quotes immediately before the three closing quotes of a
/// multiline string. They count as string content (TOML 1.0, String section).
const MAX_EXTRA_QUOTES: usize = 2;

/// The date pattern. Each `0` stands for one digit, as in `1979-05-27`.
const DATE_SHAPE: &[u8] = b"0000-00-00";

/// The start of a time, such as `07:` in `07:32:00`. A space can separate a date and time. They
/// count as a single value only if this pattern follows the space.
const TIME_START: &[u8] = b"00:";

/// Returns TOML highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    // Track open `[` and `{` delimiters, innermost last.
    let mut open: Vec<u8> = Vec::new();
    // Track whether the next word is a key.
    let mut want_key = true;
    // Track whether we're still at the start of a line. Only a leading `[` starts a table header.
    let mut line_start = true;
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let start = i;
        match c {
            b'\n' => {
                i += 1;
                // Expect a key on the new line if all delimiters are closed or the line clearly
                // starts a new key.
                if open.is_empty() || key_line(b, i) {
                    open.clear();
                    want_key = true;
                    line_start = true;
                }
                continue;
            }
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'#' => {
                i = line_end(b, i);
                out.push(Span {
                    start,
                    end: i,
                    kind: TokenKind::Comment,
                });
                continue;
            }
            _ => {}
        }
        if c == b'[' && line_start && open.is_empty() {
            i = header_end(b, i);
            out.push(Span {
                start,
                end: i,
                kind: TokenKind::Key,
            });
            want_key = false;
            line_start = false;
            continue;
        }
        line_start = false;
        if want_key {
            want_key = false;
            let end = key_end(b, i);
            if end > i {
                i = end;
                out.push(Span {
                    start,
                    end,
                    kind: TokenKind::Key,
                });
                continue;
            }
        }
        let kind = match c {
            b'"' | b'\'' => {
                i = value_string_end(b, i);
                TokenKind::String
            }
            b'0'..=b'9' => {
                i = number_end(b, i);
                TokenKind::Number
            }
            // Handle signed numbers as well as `+inf` and `-nan`.
            b'+' | b'-'
                if b.get(i + 1)
                    .is_some_and(|&n| n.is_ascii_digit() || matches!(n, b'i' | b'n')) =>
            {
                i = number_end(b, i);
                TokenKind::Number
            }
            c if c.is_ascii_alphabetic() => {
                i = word_end(b, i);
                match &text[start..i] {
                    "true" | "false" => TokenKind::Keyword,
                    "inf" | "nan" => TokenKind::Number,
                    // Other words are invalid in a value position. Leave them uncolored.
                    _ => continue,
                }
            }
            b'[' | b'{' => {
                open.push(c);
                // A key follows the opening `{` of an inline table.
                want_key = c == b'{';
                i += 1;
                continue;
            }
            b']' | b'}' => {
                // Close only the matching delimiter. Ignore stray closing delimiters so they don't
                // affect the others.
                let pair = if c == b']' { b'[' } else { b'{' };
                if open.last() == Some(&pair) {
                    open.pop();
                }
                i += 1;
                continue;
            }
            b',' => {
                // A comma introduces the next key in an inline table and another value in an array.
                want_key = open.last() == Some(&b'{');
                i += 1;
                continue;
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

/// Finds the end of a key. A key has one or more segments separated by dots with optional spaces on
/// either side. Each segment is quoted or bare. Bare keys contain letters, digits, `_`, and `-`.
/// Returns `from` if no key starts at `from`.
fn key_end(b: &[u8], from: usize) -> usize {
    let mut i = from;
    let mut end = from;
    loop {
        // Read one segment.
        let part_end = match b.get(i) {
            Some(b'"') => string_end(b, i + 1, b'"', true, false),
            Some(b'\'') => string_end(b, i + 1, b'\'', false, false),
            Some(&c) if bare(c) => {
                let mut j = i;
                while b.get(j).is_some_and(|&c| bare(c)) {
                    j += 1;
                }
                j
            }
            _ => break,
        };
        end = part_end;
        // If a dot follows after any spaces, continue with the next segment.
        let dot = skip_spaces(b, part_end);
        if b.get(dot) != Some(&b'.') {
            break;
        }
        i = skip_spaces(b, dot + 1);
    }
    end
}

/// Checks whether a byte is valid in a bare key. Permits ASCII letters, digits, `_`, and `-`.
fn bare(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
}

/// Returns the position after skipping spaces and tabs starting at `from`.
fn skip_spaces(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    i
}

/// Checks whether the line starting at `from` looks like `key = …`. If an array is unfinished, this
/// detects a new key on the next line. Arrays contain only values, which can't be followed by an
/// equals sign, so such a line must be outside the array.
fn key_line(b: &[u8], from: usize) -> bool {
    let start = skip_spaces(b, from);
    let end = key_end(b, start);
    end > start && b.get(skip_spaces(b, end)) == Some(&b'=')
}

/// Finds the end of a table header starting with `[`. Accepts both `[table]` and `[[array]]` and
/// ignores quoted `]` characters. An unfinished header stops at a comment or the end of the line,
/// excluding trailing whitespace.
fn header_end(b: &[u8], from: usize) -> usize {
    let mut i = from + 1;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => i = string_end(b, i + 1, b'"', true, false),
            b'\'' => i = string_end(b, i + 1, b'\'', false, false),
            b']' => {
                // A `[[array]]` header ends with two `]` characters.
                let double = b.get(from + 1) == Some(&b'[') && b.get(i + 1) == Some(&b']');
                return if double { i + 2 } else { i + 1 };
            }
            b'\n' | b'#' => break,
            _ => i += 1,
        }
    }
    while i > from + 1 && matches!(b[i - 1], b' ' | b'\t') {
        i -= 1;
    }
    i
}

/// Finds the end of a string value starting at a quote. Double quotes allow backslash escapes and
/// single quotes are literal. Triple-quoted strings can span lines and include one or two matching
/// quotes before the closing three. For other strings the lexer stops at an unescaped newline.
fn value_string_end(b: &[u8], from: usize) -> usize {
    let quote = b[from];
    let escapes = quote == b'"';
    if b.get(from + 1) != Some(&quote) || b.get(from + 2) != Some(&quote) {
        return string_end(b, from + 1, quote, escapes, false);
    }
    let mut end = triple_end(b, from + 3, quote, escapes);
    for _ in 0..MAX_EXTRA_QUOTES {
        if b.get(end) == Some(&quote) {
            end += 1;
        }
    }
    end
}

/// Finds the end of a number, date, or time. Values such as `0xDEAD_BEEF`, `5e+22`, and
/// `1979-05-27T07:32:00Z` contain only letters, digits, `_`, `.`, `:`, `+`, and `-`, so scanning
/// stops at any other character. If a single space separates the date and time, as in `1979-05-27
/// 07:32:00`, includes the time after the space as well.
fn number_end(b: &[u8], from: usize) -> usize {
    let scan = |mut i: usize| {
        while b.get(i).is_some_and(|&c| {
            c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'+' | b'-')
        }) {
            i += 1;
        }
        i
    };
    let end = scan(from);
    let time = end + 1;
    if shaped(&b[from..end], DATE_SHAPE)
        && b.get(end) == Some(&b' ')
        && b.get(time..time + TIME_START.len())
            .is_some_and(|t| shaped(t, TIME_START))
    {
        scan(time)
    } else {
        end
    }
}

/// Checks whether `s` matches `shape`. Each `0` in `shape` matches any one digit. All other
/// characters must match exactly.
fn shaped(s: &[u8], shape: &[u8]) -> bool {
    s.len() == shape.len()
        && s.iter().zip(shape).all(|(&c, &want)| {
            if want == b'0' {
                c.is_ascii_digit()
            } else {
                c == want
            }
        })
}

#[cfg(test)]
#[path = "../../../tests/unit/format/highlight/toml.rs"]
mod tests;
