//! Finds secrets in raw plist text. XML puts the key in `<key>` and the value in a separate tag
//! that follows. Line-based patterns miss these pairs, so the parser first builds the same tree as
//! for JSON and applies the same structural rules. The text may come from a quotation, a session
//! diff, or command output. It can be malformed or incomplete, so unclosed tags and containers
//! extend to the end of the text. Keys and values can't be distinguished in binary plist output
//! from a command, so masking covers the entire payload.

use std::ops::Range;

use super::json::in_json;
use super::{line_by_line, plist_print};
use crate::format::json::{Json, Member, Node};

/// The maximum nesting depth, the same as for JSON. All deeper values are masked regardless of key
/// name.
const MAX_DEPTH: usize = 256;

/// Tags used in plists. See <https://www.apple.com/DTDs/PropertyList-1.0.dtd>. An unrecognized `<`
/// counts as text.
const TAGS: [&str; 10] = [
    "key", "dict", "array", "string", "data", "date", "integer", "real", "true", "false",
];

/// The start of an XML comment.
const COMMENT: &str = "<!--";

/// The binary plist signature. See
/// <https://github.com/apple-oss-distributions/CF/blob/main/CFBinaryPList.c>.
pub(crate) const BINARY: &str = "bplist00";

/// Returns the ranges to mask in the original text. Each fits on one line and excludes leading and
/// trailing whitespace.
pub(super) fn find(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if let Some(range) = binary(text) {
        add_lines(text, range, &mut found);
    }
    if !text.contains("<key") && !text.contains("=>") {
        return found;
    }
    // A diff lists old lines followed by new lines. Read the two sides separately to pair each
    // value with its own key.
    if text.lines().any(|line| line.starts_with(['+', '-'])) {
        for other in ['+', '-'] {
            fields(&one_side(text, other), &mut found);
        }
    } else {
        fields(text, &mut found);
    }
    found
}

/// Splits the original text on this side into lines and trims whitespace. When a multiline value
/// spans placeholder lines from the other side, those lines stay outside the masked ranges.
fn fields(text: &str, out: &mut Vec<Range<usize>>) {
    if text.contains("=>") {
        plist_print::find(text, out);
    }
    if text.contains("<key") {
        let mut found = Vec::new();
        read(text, false, &mut found);
        // A comment can contain an entire disabled key-value pair or appear between a key and its
        // value. Read the text again with comments treated as ordinary content.
        if text.contains(COMMENT) {
            read(text, true, &mut found);
        }
        for range in found {
            add_lines(text, range, out);
        }
    }
}

/// Collects the nonblank part of each line. Spaces already replace the leading diff markers.
pub(super) fn add_lines(text: &str, range: Range<usize>, out: &mut Vec<Range<usize>>) {
    out.extend(line_by_line(text, range).into_iter().filter_map(|line| {
        let kept = text[line.clone()].trim();
        let start = line.end - text[line].trim_start().len();
        (!kept.is_empty()).then(|| start..start + kept.len())
    }));
}

/// Returns one side of a diff. Replaces the other side's lines and this side's diff markers with
/// the same number of bytes of spaces to preserve offsets and relative indentation.
fn one_side(text: &str, other: char) -> String {
    let mut side = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.starts_with(other) {
            side.extend(std::iter::repeat_n(' ', line.trim_end_matches('\n').len()));
            if line.ends_with('\n') {
                side.push('\n');
            }
        } else if let Some(body) = line.strip_prefix(['+', '-']) {
            side.push(' ');
            side.push_str(body);
        } else {
            side.push_str(line);
        }
    }
    side
}

/// Locates a binary plist payload from just after the signature to the end of the text. To exclude
/// mentions in prose, one of the next four characters must be a decoding replacement character or a
/// control character other than ASCII whitespace.
fn binary(text: &str) -> Option<Range<usize>> {
    text.match_indices(BINARY)
        .map(|(at, mark)| at + mark.len())
        .find(|&start| {
            text[start..].chars().take(4).any(|c| {
                c == char::REPLACEMENT_CHARACTER || c.is_control() && !c.is_ascii_whitespace()
            })
        })
        .map(|start| start..text.len())
}

/// Parses `text` into a tree and uses its structure to find secrets. When `comments` is true, tags
/// inside comments count too.
fn read(text: &str, comments: bool, found: &mut Vec<Range<usize>>) {
    // Treat the outermost level as a dictionary so keys and values can pair up even in a fragment.
    let mut open = vec![Container::new(false, 0)];
    // The number of containers still open beyond the depth limit and therefore absent from the
    // tree.
    let mut deeper = 0_usize;
    let mut at = 0;
    while let Some(tag) = next_tag(text, at, comments) {
        at = tag.end;
        let container = matches!(tag.name, "dict" | "array");
        if tag.closes {
            if !container {
            } else if deeper > 0 {
                deeper -= 1;
            } else if open.len() > 1 {
                close(&mut open, tag.end);
            }
            continue;
        }
        if tag.empty || matches!(tag.name, "true" | "false") {
            if tag.name == "key" {
                name(&mut open, at..at, text);
            } else {
                add(&mut open, node(tag.start..tag.end, None, Json::Null));
            }
            continue;
        }
        if container {
            if deeper > 0 || open.len() > MAX_DEPTH {
                deeper += 1;
            } else {
                open.push(Container::new(tag.name == "array", tag.start));
            }
            continue;
        }
        let content = at..content_end(text, at);
        at = content.end;
        if tag.name == "key" {
            name(&mut open, content, text);
        } else if deeper > 0 {
            found.push(content);
        } else {
            let written = decoded(&text[content.clone()]);
            let value = match tag.name {
                "integer" | "real" => Json::Number(written.trim().to_owned()),
                _ => Json::String(written),
            };
            add(&mut open, node(content.clone(), Some(content), value));
        }
    }
    while open.len() > 1 {
        close(&mut open, text.len());
    }
    if let Some(root) = open.pop() {
        in_json(&root.finish(text.len()), None, found);
    }
}

/// A dictionary or array that hasn't closed yet.
struct Container {
    /// The starting byte offset.
    start: usize,
    array: bool,
    entries: Vec<Entry>,
}

/// A key and the values that follow it. Normally there's just one, but a diff can list the old and
/// new values in succession, and comments can retain disabled values. All belong to this key. A
/// value without a key forms its own entry.
struct Entry {
    /// The key name and its range.
    key: Option<(String, Range<usize>)>,
    values: Vec<Node>,
}

impl Container {
    fn new(array: bool, start: usize) -> Self {
        Self {
            start,
            array,
            entries: Vec::new(),
        }
    }

    /// Turns the container into a tree node ending at `end`. A key inside an array indicates
    /// incomplete text, so the parser treats the array as a dictionary to preserve the key name.
    fn finish(self, end: usize) -> Node {
        let value = if self.array && self.entries.iter().all(|entry| entry.key.is_none()) {
            Json::Array(self.entries.into_iter().flat_map(|e| e.values).collect())
        } else {
            Json::Object(self.entries.into_iter().filter_map(Entry::member).collect())
        };
        node(self.start..end, None, value)
    }
}

impl Entry {
    /// Returns a tree member, or nothing if no value has arrived yet.
    fn member(mut self) -> Option<Member> {
        let first = self.values.first()?.start;
        let end = self.values.last()?.end;
        let value = if self.values.len() == 1 {
            self.values.pop()?
        } else {
            node(first..end, None, Json::Array(self.values))
        };
        let (name, name_at) = self.key.unwrap_or_else(|| (String::new(), first..first));
        Some(Member {
            name,
            name_at,
            value,
        })
    }
}

/// Creates a tree node. `content` is the range of its text.
fn node(range: Range<usize>, content: Option<Range<usize>>, value: Json) -> Node {
    Node {
        path_id: String::new(),
        string_span: content,
        start: range.start,
        end: range.end,
        value,
    }
}

/// Starts a new key in the innermost container.
fn name(open: &mut [Container], at: Range<usize>, text: &str) {
    if let Some(last) = open.last_mut() {
        last.entries.push(Entry {
            key: Some((decoded(&text[at.clone()]), at)),
            values: Vec::new(),
        });
    }
}

/// Adds a value to the innermost container under the most recent key.
fn add(open: &mut [Container], value: Node) {
    if let Some(last) = open.last_mut() {
        match last.entries.last_mut() {
            Some(entry) => entry.values.push(value),
            None => last.entries.push(Entry {
                key: None,
                values: vec![value],
            }),
        }
    }
}

/// Closes the innermost container and adds it to its parent.
fn close(open: &mut Vec<Container>, end: usize) {
    if let Some(done) = open.pop() {
        add(open, done.finish(end));
    }
}

/// A tag in the original text.
struct Tag<'t> {
    name: &'t str,
    start: usize,
    end: usize,
    /// Whether this is a closing tag such as `</string>`.
    closes: bool,
    /// Whether this is an empty tag such as `<string/>`.
    empty: bool,
}

/// Finds the first tag starting at or after `from`. Skips comments when `comments` is false.
fn next_tag(text: &str, from: usize, comments: bool) -> Option<Tag<'_>> {
    let mut at = from;
    loop {
        at += text[at..].find('<')?;
        if !comments && text[at..].starts_with(COMMENT) {
            at = after(text, at, "-->");
        } else if let Some(tag) = tag_at(text, at) {
            return Some(tag);
        } else {
            at += 1;
        }
    }
}

/// Reads the tag beginning with `<` at `start`.
fn tag_at(text: &str, start: usize) -> Option<Tag<'_>> {
    let rest = &text[start + 1..];
    let named = rest.strip_prefix('/').unwrap_or(rest);
    let length = named
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(named.len());
    let (name, tail) = named.split_at(length);
    if !TAGS.contains(&name) || !tail.starts_with([' ', '\t', '\r', '\n', '/', '>']) {
        return None;
    }
    // A tag can't contain another `<`. If one appears before the closing delimiter, the tag is
    // incomplete.
    let close = tail.find(['<', '>'])?;
    tail[close..].starts_with('>').then(|| Tag {
        name,
        start,
        end: text.len() - tail.len() + close + 1,
        closes: named.len() < rest.len(),
        empty: tail[..close].trim_end().ends_with('/'),
    })
}

/// Finds the end of the text content beginning at `start`. Tags in comments and CDATA don't end the
/// content.
fn content_end(text: &str, start: usize) -> usize {
    let mut at = start;
    while let Some(found) = text[at..].find('<') {
        at += found;
        if text[at..].starts_with(COMMENT) {
            at = after(text, at, "-->");
        } else if text[at..].starts_with(CDATA) {
            at = after(text, at, "]]>");
        } else if tag_at(text, at).is_some() {
            return at;
        } else {
            at += 1;
        }
    }
    text.len()
}

/// The start of a CDATA section. The text inside stays undecoded.
const CDATA: &str = "<![CDATA[";

/// Returns the position just after the next `mark` starting at `from`, or the end of the text if
/// it's missing.
fn after(text: &str, from: usize, mark: &str) -> usize {
    text[from..]
        .find(mark)
        .map_or(text.len(), |at| from + at + mark.len())
}

/// Returns the value the text represents by removing comments, extracting CDATA text, and decoding
/// character references.
fn decoded(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    while let Some(found) = raw[at..].find(['<', '&']) {
        out.push_str(&raw[at..at + found]);
        at += found;
        let rest = &raw[at..];
        if rest.starts_with(COMMENT) {
            at = after(raw, at, "-->");
        } else if let Some(inner) = rest.strip_prefix(CDATA) {
            out.push_str(inner.split("]]>").next().unwrap_or(inner));
            at = after(raw, at, "]]>");
        } else if let Some((c, length)) = reference(rest) {
            out.push(c);
            at += length;
        } else {
            out.push_str(&rest[..1]);
            at += 1;
        }
    }
    out.push_str(&raw[at..]);
    out
}

/// Reads a leading character reference such as `&amp;` or `&#75;`. Returns the character it
/// represents and the length of the reference.
fn reference(text: &str) -> Option<(char, usize)> {
    let length = text.bytes().take(12).position(|b| b == b';')?;
    let name = text[..length].strip_prefix('&')?;
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    };
    Some((c, length + 1))
}
