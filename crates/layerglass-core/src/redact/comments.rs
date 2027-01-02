//! Detects secrets separately in JSONC and JSON5 content and comments so quotes or brackets in
//! comments can't interfere with the configuration structure.
use crate::{
    format::{
        highlight::string_end,
        json::{Node, comment_end, space_char},
    },
    model::Lang,
};
use std::ops::Range;

/// Replaces comments with an equal number of space bytes to preserve newlines and original byte
/// offsets. Reads unterminated block comments through the end of the file.
pub(crate) fn commented_json(text: &str, node: Option<&Node>, lang: Lang) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut clean = None;
    let mut found = Vec::new();
    while let Some(&b) = bytes.get(at) {
        match b {
            b'"' | b'\'' if b == b'"' || lang == Lang::Json5 => {
                at = string_end(bytes, at + 1, b, true, false)
            }
            b'/' => {
                let Some(end) = comment_end(text, at, lang) else {
                    at += 1;
                    continue;
                };
                let end = comment_group(text, at, end.unwrap_or(bytes.len()), lang, &mut found);
                let masked = clean.get_or_insert_with(|| bytes.to_vec());
                for b in &mut masked[at..end] {
                    if !matches!(b, b'\n' | b'\r') {
                        *b = b' ';
                    }
                }
                at = end;
            }
            _ => at += 1,
        }
    }
    let plain = clean
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or(text);
    super::collect(plain, node, lang, &mut found);
    // A malformed URL can look like a comment, or only a container's key may be commented out.
    // Check the original text for both cases too.
    if lang == Lang::Jsonc && node.is_none() && clean.is_some() {
        super::collect(text, None, lang, &mut found);
    }
    super::ordered(text, found)
}

/// Treats adjacent comments as potentially part of one disabled configuration block. Removes only
/// comment markers and collects secrets in plain text and containers at their original offsets.
fn comment_group(
    text: &str,
    start: usize,
    mut end: usize,
    lang: Lang,
    found: &mut Vec<Range<usize>>,
) -> usize {
    let mut plain = String::new();
    let mut at = start;
    loop {
        append_comment(&text[at..end], &mut plain);
        at = text.len()
            - text[end..]
                .trim_start_matches(|c| space_char(c, lang))
                .len();
        let Some(next) = comment_end(text, at, lang) else {
            break;
        };
        plain.push_str(&text[end..at]);
        end = next.unwrap_or(text.len());
    }
    let mut ranges = super::find(&plain);
    super::json_text::find(&plain, true, &mut ranges);
    found.extend(ranges.into_iter().map(|r| r.start + start..r.end + start));
    end
}

/// Replaces comment delimiters and leading asterisks on block comment lines with equal-length runs
/// of spaces, preserving field indentation and original offsets.
fn append_comment(raw: &str, plain: &mut String) {
    plain.push_str("  ");
    let body = &raw[2..];
    if raw.starts_with("//") {
        plain.push_str(body);
        return;
    }
    let inner = body.strip_suffix("*/").unwrap_or(body);
    for line in inner.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('*') {
            plain.push_str(&line[..line.len() - trimmed.len()]);
            plain.push(' ');
            plain.push_str(rest);
        } else {
            plain.push_str(line);
        }
    }
    if inner.len() < body.len() {
        plain.push_str("  ");
    }
}
