//! Shared handling of whitespace, comments, and JSON5 identifiers across JSON variants. Positions
//! refer to the unmodified source.
use super::{Code, Error};
use crate::model::Lang;
use regex::Regex;
use std::sync::LazyLock;

/// JSON5 uses ECMAScript 5.1 whitespace, including Unicode spaces and line separators.
pub(crate) fn space_char(c: char, lang: Lang) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
        || lang == Lang::Json5 && (c == '\u{feff}' || c.is_whitespace() && c != '\u{85}')
}

/// Returns the position after a comment. A line comment ends at a newline. A block comment with no
/// closing delimiter retains its starting position for the error.
pub(crate) fn comment_end(text: &str, at: usize, lang: Lang) -> Option<Result<usize, Error>> {
    let rest = &text[at..];
    if rest.starts_with("//") {
        let end = rest.find(|c| {
            matches!(c, '\r' | '\n') || lang == Lang::Json5 && matches!(c, '\u{2028}' | '\u{2029}')
        });
        return Some(Ok(at + end.unwrap_or(rest.len())));
    }
    Some(
        rest.strip_prefix("/*")?
            .find("*/")
            .map(|n| at + 4 + n)
            .ok_or(Error {
                at,
                code: Code::UnclosedComment,
            }),
    )
}

/// Checks the first and subsequent decoded characters against the ECMAScript 5.1 IdentifierName
/// rules.
pub(crate) fn identifier(text: &str, start: usize) -> Option<(String, usize)> {
    static LETTER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{L}\p{Nl}]").expect("letter"));
    static PART: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[\p{Mn}\p{Mc}\p{Nd}\p{Pc}\u200c\u200d]").expect("part"));
    let mut name = String::new();
    let mut at = start;
    while let Some(ch) = text[at..].chars().next() {
        let (c, width) = if ch == '\\' {
            let Some(c) = text
                .get(at..at + 6)
                .and_then(|seq| seq.strip_prefix("\\u"))
                .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
                .and_then(|digits| u32::from_str_radix(digits, 16).ok())
                .and_then(char::from_u32)
            else {
                break;
            };
            (c, 6)
        } else {
            (ch, ch.len_utf8())
        };
        let mut buf = [0; 4];
        let encoded = c.encode_utf8(&mut buf);
        let letter = matches!(c, '$' | '_')
            || c.is_ascii_alphabetic()
            || !c.is_ascii() && LETTER.is_match(encoded);
        if !letter && (at == start || !PART.is_match(encoded)) {
            break;
        }
        name.push(c);
        at += width;
    }
    (at > start).then_some((name, at))
}
