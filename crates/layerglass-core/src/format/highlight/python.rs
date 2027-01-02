//! Tokenizes Python according to the lexical analysis chapter of the Python Language Reference at
//! <https://docs.python.org/3/reference/lexical_analysis.html>. Comments, strings, numbers, and
//! keywords each have their own color. Attribute names after `.` use the key color.
//!
//! Strings include triple-quoted multiline strings and prefixes such as `f`, `r`, and `b`. The
//! whole f-string uses the string color, including expressions inside `{}`.

use super::literals::{number_end, string_end, triple_end};
use super::{Span, line_end, word_end};
use crate::model::TokenKind;

/// Python keywords from section 2.3.1 of the language reference. The soft keywords `match`, `case`,
/// `type`, and `_` often serve as ordinary names, as in `re.match`, so they don't get keyword
/// highlighting.
const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

/// Case-insensitive string prefixes from section 2.5.2 of the language reference. `r` marks raw
/// strings, `b` marks bytes, `f` marks formatted strings, and `t` marks template strings. `u` is a
/// legacy spelling. No space is allowed between the prefix and the quote.
const PREFIXES: &[&str] = &["r", "u", "b", "f", "t", "br", "rb", "fr", "rf", "tr", "rt"];

/// Returns Python highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        let start = i;
        let kind = match c {
            b'#' => {
                i = line_end(b, i);
                TokenKind::Comment
            }
            b'\'' | b'"' => {
                i = string_end_at(b, i);
                TokenKind::String
            }
            b'0'..=b'9' => {
                i = number_end(b, i);
                TokenKind::Number
            }
            b'.' if b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                i = number_end(b, i);
                TokenKind::Number
            }
            c if c.is_ascii_alphabetic() || c == b'_' || !c.is_ascii() => {
                i = word_end(b, i);
                let word = &text[start..i];
                if matches!(b.get(i), Some(b'\'' | b'"'))
                    && PREFIXES.iter().any(|p| p.eq_ignore_ascii_case(word))
                {
                    // Include the prefix in the string when it immediately precedes the quote.
                    i = string_end_at(b, i);
                    TokenKind::String
                } else if start > 0 && b[start - 1] == b'.' {
                    // An attribute name after `.`.
                    TokenKind::Key
                } else if KEYWORDS.contains(&word) {
                    TokenKind::Keyword
                } else {
                    continue;
                }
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

/// Finds the end of a string starting at a quote. Triple-quoted strings can span lines. Other
/// strings stop at the end of the line unless a trailing backslash continues them. Even in a raw
/// string, a quote after a backslash doesn't end the string, so the prefix doesn't matter here.
fn string_end_at(b: &[u8], from: usize) -> usize {
    let quote = b[from];
    if b.get(from + 1) == Some(&quote) && b.get(from + 2) == Some(&quote) {
        triple_end(b, from + 3, quote, true)
    } else {
        string_end(b, from + 1, quote, true, false)
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/format/highlight/python.rs"]
mod tests;
