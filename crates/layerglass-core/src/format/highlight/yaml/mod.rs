//! Tokenizes YAML, including front matter at the start of Markdown files, according to YAML 1.2.2
//! at <https://yaml.org/spec/1.2.2/>. Highlights keys, quoted and unquoted values, numbers, `true`,
//! `false`, `null`, and comments. The document markers `---` and `...` and directive lines starting
//! with `%` use the comment color.
//!
//! The lexer reads one line at a time. At the start of a line or after `- `, it first checks for
//! `key:`. The value follows the colon. Quoted values can span lines, but continuation lines must
//! be indented farther than the key so an unfinished quote won't color the rest of the file as a
//! string. Block scalars starting with `|` or `>` include all following lines with deeper
//! indentation. Each whole line is a string, so colons and `#` inside it don't introduce keys or
//! comments. Commas separate entries in flow collections delimited by `[ ]` or `{ }`.

/// Classifies unquoted values as numbers, literals, or strings and finds the end of quoted values.
mod scalar;

use super::{Span, line_end};
use crate::model::TokenKind;
use scalar::{kind_of, quoted_end};

/// Document start and end markers. They must appear at the very start of a line followed by
/// whitespace or the end of the line.
const MARKERS: [&[u8]; 2] = [b"---", b"..."];

/// What the lexer expects next on this line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The start of an item, which can be `- `, `key:`, or a value on its own.
    Item,
    /// The value after a colon. Another colon inside the value doesn't split it into a key and a
    /// value.
    Value,
}

/// The state the lexer tracks during a single pass over the text.
struct Lexer<'a> {
    text: &'a str,
    /// The bytes of the same text.
    b: &'a [u8],
    /// The current byte offset.
    i: usize,
    /// The byte offset where the current line starts, used to compute columns.
    line_start: usize,
    out: Vec<Span>,
    /// The nesting depth of `[` and `{`. A depth greater than 0 means the lexer is inside a flow
    /// collection.
    flow: usize,
    /// The minimum indentation in spaces for content lines while reading a block scalar.
    block: Option<usize>,
    /// The column of the key in `key:` or the dash in `- ` that owns this line's value. Block
    /// scalar contents and continuation lines of quoted values must be indented farther.
    owner: Option<usize>,
    expect: Expect,
}

/// Returns YAML highlight spans as byte ranges in `text`.
pub(super) fn spans(text: &str) -> Vec<Span> {
    let mut lexer = Lexer {
        text,
        b: text.as_bytes(),
        i: 0,
        line_start: 0,
        out: Vec::new(),
        flow: 0,
        block: None,
        owner: None,
        expect: Expect::Item,
    };
    while lexer.i < lexer.b.len() {
        lexer.line();
    }
    lexer.out
}

impl Lexer<'_> {
    /// Reads from the start of a line through its newline. If a quoted value spans lines, continues
    /// through the end of its last line.
    fn line(&mut self) {
        let b = self.b;
        let start = self.i;
        let end = line_end(b, start);
        let indent = spaces(b, start);
        self.line_start = start;
        if let Some(min) = self.block {
            let blank = b[start..end].iter().all(|&c| c == b' ' || c == b'\t');
            if blank || (indent >= min && self.marker(start).is_none()) {
                // Treat the entire line inside a block scalar as a string.
                self.push(
                    start + indent,
                    trimmed_end(b, start + indent, end),
                    TokenKind::String,
                );
                self.i = end + 1;
                return;
            }
            self.block = None;
        }
        self.owner = None;
        self.expect = Expect::Item;
        self.i = start + indent;
        if self.flow == 0 {
            if let Some(marker_end) = self.marker(start) {
                // The document's value can follow `---` on the same line, as in `--- |`.
                self.push(start, marker_end, TokenKind::Comment);
                self.i = marker_end;
                self.expect = Expect::Value;
            } else if b.get(start) == Some(&b'%') {
                // Directives such as `%YAML 1.2` take up a whole line.
                self.push(start, end, TokenKind::Comment);
                self.i = end;
            }
        }
        self.rest();
    }

    /// Reads the rest of the line and stops just past the newline.
    fn rest(&mut self) {
        let b = self.b;
        while let Some(&c) = b.get(self.i) {
            let at = self.i;
            match c {
                b'\n' => {
                    self.i += 1;
                    return;
                }
                b' ' | b'\t' => self.i += 1,
                // Only a `#` at the start of a line or after whitespace starts a comment. The one
                // in `a#b` doesn't.
                b'#' if at == self.line_start || matches!(b[at - 1], b' ' | b'\t') => {
                    self.i = line_end(b, at);
                    self.push(at, self.i, TokenKind::Comment);
                }
                b'-' if self.expect == Expect::Item && self.flow == 0 && blank_after(b, at + 1) => {
                    // The dash marks a sequence item. Another item can start right after it.
                    self.owner = Some(at - self.line_start);
                    self.i += 1;
                }
                b'[' | b'{' => {
                    self.flow += 1;
                    self.expect = Expect::Item;
                    self.i += 1;
                }
                b']' | b'}' => {
                    self.flow = self.flow.saturating_sub(1);
                    self.i += 1;
                }
                b',' if self.flow > 0 => {
                    self.expect = Expect::Item;
                    self.i += 1;
                }
                b'|' | b'>' if self.flow == 0 => self.block_header(at),
                // Skip anchors `&a`, aliases `*a`, and tags `!t` without highlighting them, then
                // continue reading the value.
                b'&' | b'*' | b'!' => self.i = self.indicator_end(at),
                b'"' | b'\'' => self.quoted(at, c),
                // YAML reserves these indicators, so they can't start an unquoted value. `? ` and
                // `: ` mark explicit keys and values.
                b'@' | b'`' | b'%' => self.i += 1,
                b'?' | b':' if blank_after(b, at + 1) => self.i += 1,
                _ => self.plain(at),
            }
        }
    }

    /// Reads a block scalar starting with `|` or `>`. Highlights the indicator as a string and
    /// treats the more deeply indented lines that follow as its content.
    fn block_header(&mut self, at: usize) {
        let mut end = at + 1;
        // The indicator can take an indentation level and a `+` or `-`, as in `|-` and `>2`.
        while self
            .b
            .get(end)
            .is_some_and(|&c| c.is_ascii_digit() || matches!(c, b'+' | b'-'))
        {
            end += 1;
        }
        self.push(at, end, TokenKind::String);
        self.block = Some(self.owner.map_or(0, |col| col + 1));
        self.i = end;
    }

    /// Finds the end of an anchor, alias, or tag. Whitespace ends it, as do commas, brackets, and
    /// braces in flow collections.
    fn indicator_end(&self, at: usize) -> usize {
        let mut i = at + 1;
        while let Some(&c) = self.b.get(i) {
            if c.is_ascii_whitespace()
                || (self.flow > 0 && matches!(c, b',' | b'[' | b']' | b'{' | b'}'))
            {
                break;
            }
            i += 1;
        }
        i
    }

    /// Reads a quoted value. It's a key if it starts an item and a colon follows it. Otherwise it's
    /// a string.
    fn quoted(&mut self, at: usize, quote: u8) {
        let col = at - self.line_start;
        // Continuation lines must be indented past the key or dash that introduces the value. If
        // the line has neither, use the value's own column.
        let end = quoted_end(self.b, at, quote, self.owner.unwrap_or(col));
        // For a multiline value, count subsequent columns from the start of its last line.
        if let Some(n) = self.b[at..end].iter().rposition(|&c| c == b'\n') {
            self.line_start = at + n + 1;
        }
        self.i = end;
        if self.expect == Expect::Item
            && let Some(after) = self.colon_after(end)
        {
            self.push(at, end, TokenKind::Key);
            self.owner = Some(col);
            self.expect = Expect::Value;
            self.i = after;
        } else {
            self.push(at, end, TokenKind::String);
        }
    }

    /// Checks for a colon after a quoted value, skipping spaces, and returns the position just past
    /// it if present. In a block, whitespace or the end of the line must follow the colon. In a
    /// flow collection, the value can follow the colon immediately after a quoted key, as in
    /// `{"a":1}`.
    fn colon_after(&self, from: usize) -> Option<usize> {
        let mut i = from;
        while matches!(self.b.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        let colon = self.b.get(i) == Some(&b':');
        (colon && (self.flow > 0 || blank_after(self.b, i + 1))).then_some(i + 1)
    }

    /// Reads an unquoted value. At the start of an item, the part before `: ` is the key.
    /// Otherwise, highlights the entire value according to its form. A block value ends at the end
    /// of the line or at ` #`. Commas, brackets, and braces also end values in flow collections.
    /// Excludes trailing whitespace.
    fn plain(&mut self, at: usize) {
        let b = self.b;
        let mut i = at;
        let mut end = at;
        let mut key = false;
        while let Some(&c) = b.get(i) {
            let colon = c == b':'
                && (blank_after(b, i + 1)
                    || (self.flow > 0 && matches!(b.get(i + 1), Some(b',' | b']' | b'}'))));
            if c == b'\n'
                || (colon && self.expect == Expect::Item)
                || (c == b'#' && i > at && matches!(b[i - 1], b' ' | b'\t'))
                || (self.flow > 0 && matches!(c, b',' | b'[' | b']' | b'{' | b'}'))
            {
                key = colon && self.expect == Expect::Item;
                break;
            }
            i += 1;
            if !matches!(c, b' ' | b'\t') {
                end = i;
            }
        }
        if key {
            self.push(at, end, TokenKind::Key);
            self.owner = Some(at - self.line_start);
            self.expect = Expect::Value;
            // Skip the colon.
            self.i = i + 1;
        } else {
            // `at` and `end` should both fall on character boundaries. Use `get` to fall back to
            // string highlighting safely if either doesn't.
            let kind = self.text.get(at..end).map_or(TokenKind::String, kind_of);
            self.push(at, end, kind);
            self.i = i;
        }
    }

    /// Returns the position past the document marker `---` or `...` if the line starting at `at`
    /// begins with one.
    fn marker(&self, at: usize) -> Option<usize> {
        MARKERS.iter().find_map(|m| {
            let end = at + m.len();
            (self.b.get(at..end) == Some(*m) && blank_after(self.b, end)).then_some(end)
        })
    }

    /// Records a span unless it's empty.
    fn push(&mut self, start: usize, end: usize, kind: TokenKind) {
        if start < end {
            self.out.push(Span { start, end, kind });
        }
    }
}

/// Counts consecutive spaces starting at `from`. YAML allows only spaces for indentation.
fn spaces(b: &[u8], from: usize) -> usize {
    b.get(from..)
        .map_or(0, |rest| rest.iter().take_while(|&&c| c == b' ').count())
}

/// Checks whether `from` points to whitespace, a newline, or the end of the text. Only then does
/// the preceding dash, colon, or document marker have special meaning.
fn blank_after(b: &[u8], from: usize) -> bool {
    matches!(b.get(from), None | Some(b' ' | b'\t' | b'\n'))
}

/// Finds the end of `start..end` after trimming trailing whitespace.
fn trimmed_end(b: &[u8], start: usize, end: usize) -> usize {
    let mut end = end;
    while end > start && matches!(b[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    end
}

#[cfg(test)]
#[path = "../../../../tests/unit/format/highlight/yaml.rs"]
mod tests;
