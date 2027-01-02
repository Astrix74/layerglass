//! Locates complete values of sensitive fields in raw YAML when invalid syntax prevents building a
//! configuration tree. Uses field indentation and quote boundaries to collect plain, folded, and
//! block text. The same entry point handles anchors and tags.

use std::ops::Range;

use super::harmless::harmless;
use super::patterns::YAML_VALUE;

/// Collects complete values from known sensitive fields, then applies the same checks for variable
/// references and counts. When there's no configuration tree, `containers` includes flow
/// collections. Returns per-line ranges for displaying text, searching, and revealing secrets.
pub(super) fn find(text: &str, containers: bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    // Skip lines belonging to the previous value so text that looks like a field inside a multiline
    // value doesn't trigger repeated scans.
    let mut covered_end = 0;
    for caps in YAML_VALUE.captures_iter(text) {
        let (Some(header), Some(prefix), Some(key)) =
            (caps.whole(), caps.name("prefix"), caps.name("key"))
        else {
            continue;
        };
        if header.range.start < covered_end {
            continue;
        }
        let indent = prefix.text.len();
        let start = caps
            .name("value")
            .map(|value| value.range.start)
            .or_else(|| {
                caps.name("explicit")?;
                explicit_value(text, header.range.end, indent)
            });
        let Some(start) = start else { continue };
        let range = value_range(text, start, indent, containers);
        covered_end = range.end;
        if !harmless(key.text, &text[range.clone()]) {
            out.extend(super::line_by_line(text, range));
        }
    }
    out
}

/// Finds the `: value` for `? password` on the next line at the same indentation. Blank lines and
/// comments can intervene.
fn explicit_value(text: &str, start: usize, indent: usize) -> Option<usize> {
    let mut at = start;
    for line in text[start..].split_inclusive('\n') {
        let content = line.trim();
        if !content.is_empty() && !content.starts_with('#') {
            let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
            return (spaces == indent && content.starts_with(':')).then_some(at + spaces + 1);
        }
        at += line.len();
    }
    None
}

/// Skips anchors, tags, and whitespace before the value and finds its end according to its syntax.
/// Returns the original byte range, including content across lines.
fn value_range(text: &str, start: usize, indent: usize, containers: bool) -> Range<usize> {
    let line_end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    let mut value = text[start..line_end].trim_start();
    while value.starts_with(['&', '!']) {
        value = value
            .find(char::is_whitespace)
            .map_or("", |at| value[at..].trim_start());
    }
    let start = line_end - value.len();
    match value.as_bytes().first() {
        Some(quote @ (b'\'' | b'"')) => quoted_range(text, start + 1, *quote),
        Some(b'|' | b'>') => indented_range(text, line_end, indent, line_end..line_end),
        Some(b'{' | b'[') if containers => flow_range(text, start),
        // For containers that parse successfully and for raw JSON scans, each member keeps its own
        // secret ID.
        Some(b'{' | b'[') => start..start,
        _ => {
            let end = start + value.trim_end_matches([' ', '\t', ',', ';']).len();
            indented_range(text, line_end, indent, start..end)
        }
    }
}

/// Locates a sensitive list or object by matching delimiters when there's no configuration tree.
/// Follows YAML text rules to skip delimiters inside quotes and comments at the ends of lines.
pub(super) fn flow_range(text: &str, start: usize) -> Range<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0_usize;
    let mut at = start;
    while at < bytes.len() {
        if document_boundary(text, at) {
            break;
        }
        match bytes[at] {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return start..at + 1;
                }
            }
            quote @ (b'\'' | b'"') => {
                at = quoted_range(text, at + 1, quote).end;
                if bytes.get(at) != Some(&quote) {
                    break;
                }
            }
            b'#' if at > 0 && bytes[at - 1].is_ascii_whitespace() => {
                at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    start..at
}

/// Checks whether the current byte lies on a line containing a standalone YAML document separator.
/// The caller scans byte by byte, so this checks for the start of a line before reading UTF-8 text.
fn document_boundary(text: &str, at: usize) -> bool {
    (at == 0 || text.as_bytes()[at - 1] == b'\n')
        && matches!(
            text[at..].lines().next().unwrap_or("").trim_end(),
            "---" | "..."
        )
}

/// Collects subsequent indented lines. Plain values, values with a blank first line, and block
/// values all end when indentation returns to the field level. Blank lines within the value are
/// preserved.
fn indented_range(
    text: &str,
    line_end: usize,
    indent: usize,
    mut range: Range<usize>,
) -> Range<usize> {
    let start = (line_end + 1).min(text.len());
    let mut at = start;
    for line in text[start..].split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let content = body.trim_start_matches([' ', '\t']);
        if !content.is_empty() {
            let spaces = body.len() - content.len();
            if spaces <= indent {
                break;
            }
            if range.is_empty() {
                range.start = at + spaces;
            }
            range.end = at + body.len();
        }
        at += line.len();
    }
    range
}

/// Follows a quoted value across lines to the matching quote. Double-quoted values use backslash
/// escapes. Single-quoted values escape a quote by doubling it. If the closing quote is missing,
/// the scan stops at a document separator so the Markdown body after the front matter stays
/// readable.
fn quoted_range(text: &str, start: usize, quote: u8) -> Range<usize> {
    let bytes = text.as_bytes();
    let mut at = start;
    while at < bytes.len() {
        if document_boundary(text, at) {
            return start..at;
        }
        if bytes[at] == quote {
            if quote == b'\'' && bytes.get(at + 1) == Some(&quote) {
                at += 2;
                continue;
            }
            return start..at;
        }
        if quote == b'"' && bytes[at] == b'\\' {
            at += 1;
        }
        at += 1;
    }
    start..bytes.len()
}
