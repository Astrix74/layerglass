//! Supplements masking using the original JSON text. Maps secrets found in decoded strings back to
//! source byte offsets so viewing the file and revealing secrets use the same IDs. Even in
//! malformed input, follows recognizable keys, lists, and objects to mask sensitive values.
//! Extracts masking ranges here and leaves error reporting to the strict parser. Escapes follow RFC
//! 8259 and use the decoder in `format::json`.

use std::ops::Range;

use super::harmless::SecretKey;
use super::patterns::SECRET_NAME;
use crate::format::json;

/// Scans JSON strings and appends secret ranges to `out`. When `damaged` is true, also retains
/// container context for sensitive keys. Reads tokens and brackets one at a time in linear time.
/// Unterminated strings extend to the end of the line.
pub(super) fn find(text: &str, damaged: bool, out: &mut Vec<Range<usize>>) {
    let bytes = text.as_bytes();
    let mut at = 0;
    // Each container inherits the rules of its parent field. Popping the stack restores the
    // previous level's rules.
    let mut parents: Vec<Option<SecretKey>> = Vec::new();
    let mut key: Option<SecretKey> = None;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                let start = at;
                let (content, end) = string_span(text, start);
                at = end;
                // If the closing quote is missing, add one just for decoding the prefix read on
                // this line. Offsets still refer to the original text.
                let written = &text[start..end];
                let decoded = if end == content.end {
                    json::parse(&format!("{written}\"")).ok()
                } else {
                    json::parse(written).ok()
                };
                let value = decoded.as_ref().and_then(json::Node::as_str);
                let is_key = text[end..].trim_start().starts_with(':');
                if let Some(value) = value {
                    decoded_ranges(text, start, value, out);
                }
                if damaged && is_key {
                    let name = value.unwrap_or(&text[content.clone()]);
                    key = parents
                        .last()
                        .copied()
                        .flatten()
                        .or_else(|| SECRET_NAME.is_match(name).then(|| SecretKey::new(name)));
                } else if damaged
                    && let Some(name) = &key
                    && !name.harmless(value.unwrap_or(&text[content.clone()]))
                {
                    out.push(content);
                }
            }
            b'{' | b'[' => {
                parents.push(key);
                at += 1;
            }
            b'}' | b']' => {
                parents.pop();
                key = parents.last().copied().flatten();
                at += 1;
            }
            b',' => {
                key = parents.last().copied().flatten();
                at += 1;
            }
            b':' | b' ' | b'\t' | b'\r' | b'\n' => at += 1,
            _ => {
                let start = at;
                while at < bytes.len() && !b"{}[],:\" \t\r\n".contains(&bytes[at]) {
                    at += 1;
                }
                if damaged
                    && let Some(name) = &key
                    && !name.harmless(&text[start..at])
                {
                    out.push(start..at);
                }
            }
        }
    }
}

/// Returns the content range and the offset just past the closing quote, before any trailing
/// whitespace. Escaped quotes stay in the content. Without a closing quote, the first unescaped
/// line break or the end of the text ends the range.
fn string_span(text: &str, start: usize) -> (Range<usize>, usize) {
    let bytes = text.as_bytes();
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => return (start + 1..at, at + 1),
            b'\n' | b'\r' => break,
            b'\\' => at += 1,
            _ => {}
        }
        at += 1;
    }
    let end = at.min(bytes.len());
    (start + 1..end, end)
}

/// Finds secrets in the decoded string and maps their boundaries back to the source. The cursor
/// moves only forward, so multiple matches share a single pass over the characters.
fn decoded_ranges(text: &str, start: usize, decoded: &str, out: &mut Vec<Range<usize>>) {
    let ranges = super::find(decoded);
    if ranges.is_empty() {
        return;
    }
    let mut chars = decoded.chars();
    let mut plain_at = 0;
    let mut raw_at = start + 1;
    for range in ranges {
        let mut mapped = [0; 2];
        for (index, boundary) in [range.start, range.end].into_iter().enumerate() {
            while plain_at < boundary {
                let Some(ch) = chars.next() else { return };
                // A JSON escape takes two bytes, a Unicode escape takes six, and a surrogate pair
                // takes twelve.
                raw_at += match text.as_bytes().get(raw_at..raw_at + 2) {
                    Some(b"\\u") if u32::from(ch) > 0xffff => 12,
                    Some(b"\\u") => 6,
                    Some([b'\\', _]) => 2,
                    _ => ch.len_utf8(),
                };
                plain_at += ch.len_utf8();
            }
            mapped[index] = raw_at;
        }
        out.push(mapped[0]..mapped[1]);
    }
}
