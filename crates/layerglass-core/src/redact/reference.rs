//! Finds explicit defaults in shell variable references such as `${API_TOKEN:-abc}`. Checks only
//! names that suggest secrets and treats defaults like literal values. `redact::find` calls
//! `defaults` and combines the resulting ranges with those from other patterns.

use std::ops::Range;

use super::captures_if;
use super::harmless::harmless;
use super::pattern::Present;
use super::patterns::{REFERENCE_DEFAULT, SECRET_NAME, place};

/// Quotes that can surround a value, longest first. Trying the forms with backslashes first keeps
/// the backslash in `\"` out of the value. These forms occur when a JSON string contains the
/// reference, as in a command in a settings file.
const QUOTES: [&str; 4] = ["\\\"", "\\'", "\"", "'"];

/// Returns the range of an explicit default in a variable reference. `start` is just past the
/// operator (after `${NAME:-`). The scan runs from there to just before the matching `}`, including
/// nested `${…}` references in full. A quoted `}` belongs to the value. The three quote forms are
/// `"`, `'`, and `\"` inside JSON strings. Inside `"`, an escaped `\"` is a literal quote. If the
/// closing delimiter is missing, the range extends to the end of the line. The scan visits each
/// byte only once.
fn default_span(text: &str, start: usize) -> Range<usize> {
    let bytes = text.as_bytes();
    // The current quote is `"`, `'`, or a JSON-escaped `\"` (stored as `\\`). Outside quotes the
    // state is `None`.
    let mut quote: Option<u8> = None;
    // The nesting depth of `${`.
    let mut depth = 0usize;
    let mut at = start;
    while at < bytes.len() {
        let next = bytes.get(at + 1).copied();
        match (quote, bytes[at]) {
            (_, b'\n') => break,
            // A JSON-escaped `\"` opens the quoted text and the next `\"` closes it. Skip both
            // bytes of `\\` inside it as one backslash.
            (Some(b'\\'), b'\\') => {
                if next == Some(b'"') {
                    quote = None;
                }
                at += 2;
                continue;
            }
            (Some(b'\\'), _) => {}
            // Inside `"`, take the character after a backslash literally.
            (Some(b'"'), b'\\') => {
                at += 2;
                continue;
            }
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, b'\\') => {
                if next == Some(b'"') {
                    quote = Some(b'\\');
                }
                // Outside quotes, also take the character after a backslash literally.
                at += 2;
                continue;
            }
            (None, b'"' | b'\'') => quote = Some(bytes[at]),
            (None, b'$') if next == Some(b'{') => {
                depth += 1;
                at += 2;
                continue;
            }
            (None, b'}') if depth == 0 => return start..at,
            (None, b'}') => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    // Skipping two bytes may take us past the end of the line or text.
    start..at.min(bytes.len())
}

/// Returns the literal text of a default. Omits variable names and syntactic quotes but keeps
/// escaped characters and the defaults of nested references. Pure references (`${A:=${B:-}}`,
/// `$HOME`) yield an empty string. Text following the positional parameter `$1` remains literal.
/// The second result flags a literal dollar sign so later checks preserve its meaning.
fn beyond_references(default: &str) -> (String, bool) {
    let mut out = String::new();
    let mut chars = default.chars().peekable();
    let mut single_quoted = false;
    let mut literal_dollar = false;
    // Whether the character can occur in a variable name.
    let in_name = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
    while let Some(c) = chars.next() {
        if c == '\'' {
            single_quoted = !single_quoted;
            continue;
        }
        if single_quoted {
            literal_dollar |= c == '$';
            out.push(c);
            continue;
        }
        match c {
            '$' => {
                // Match `${name` followed by an optional `:` and an operator, or `$name`.
                if chars.next_if_eq(&'{').is_some() {
                    while chars.next_if(in_name).is_some() {}
                    chars.next_if_eq(&':');
                    chars.next_if(|c| matches!(c, '-' | '=' | '+' | '?'));
                } else if chars
                    .next_if(|c| c.is_ascii_alphabetic() || *c == '_')
                    .is_some()
                {
                    while chars.next_if(in_name).is_some() {}
                } else if chars.next_if(char::is_ascii_digit).is_some() {
                    // An unbraced shell positional parameter takes only one digit. The braced case
                    // above handles `${12}`.
                } else {
                    out.push(c);
                }
            }
            '\\' => {
                // An escaped dollar sign is literal, so keep the name that follows it too.
                if let Some(literal) = chars.next() {
                    literal_dollar |= literal == '$';
                    // JSON-escaped quotes around a default still act as delimiters.
                    if literal != '"' {
                        out.push(literal);
                    }
                }
            }
            '}' | '"' => {}
            _ => out.push(c),
        }
    }
    (out, literal_dollar)
}

/// Returns the part of the `value` range in `text` left after stripping surrounding quotes. The
/// quotes can be `"` or `'`, optionally preceded by a backslash. A reference inside a JSON string,
/// such as a command in a settings file, uses `\"`. Without an opening quote, returns the original
/// range. Without a matching closing quote, strips only the opening quote.
fn unquoted(text: &str, value: Range<usize>) -> Range<usize> {
    let written = &text[value.clone()];
    for quote in QUOTES {
        if let Some(rest) = written.strip_prefix(quote) {
            let closed = rest.len() >= quote.len() && rest.ends_with(quote);
            return value.start + quote.len()..value.end - if closed { quote.len() } else { 0 };
        }
    }
    value
}

/// Returns the ranges of explicit defaults in `text` for variables whose names suggest secrets.
/// `present` holds the results of one pass with `FIND_SET`. Skips the search if no reference
/// pattern matched.
pub(super) fn defaults(text: &str, present: &Present) -> Vec<Range<usize>> {
    // For an explicit default like `${API_TOKEN:-abc}`, check only names that suggest secrets and
    // treat the value like a literal. Mask the entire default, including nested references such as
    // `${API_TOKEN:-${OTHER:-abc}}`, since their defaults can supply the secret's value.
    // `walked_to` marks the end of the last default examined. References starting inside it were
    // already covered, so skip them to scan each line only once.
    let mut found = Vec::new();
    let mut walked_to = 0;
    for caps in captures_if(present, place::REFERENCE_DEFAULT, &REFERENCE_DEFAULT, text) {
        let (Some(head), Some(key)) = (caps.whole(), caps.name("key")) else {
            continue;
        };
        if head.range.start < walked_to || !SECRET_NAME.is_match(key.text) {
            continue;
        }
        let span = default_span(text, head.range.end);
        walked_to = span.end;
        let default = &text[span.clone()];
        let (written, literal_dollar) = beyond_references(default);
        // In a nested reference like `${MAX_TOKENS:-${API_KEY:-12345678}}`, the literal may supply
        // the inner variable's value. We don't check it separately, so don't exempt numbers based
        // on the outer name. Check the value as if the key were `password`.
        let name = if default.contains("${") {
            "password"
        } else {
            key.text
        };
        // There's nothing to mask if the default is empty, consists entirely of references
        // (`${A:=${B:-}}`), or is clearly harmless, like `true`.
        if !written.is_empty() && (!harmless(name, &written) || literal_dollar) {
            found.push(unquoted(text, span));
        }
    }
    found
}
