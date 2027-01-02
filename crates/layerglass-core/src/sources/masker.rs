//! Masks every secret in text copied from files into reports, including keys, values, and parts of
//! values. Readers use it through `JsonFile` in `reading`. Both `Loaded::masked_text` and search
//! use it to mask the entire text.

use std::ops::Range;

use crate::format::json::{self, Node};
use crate::format::position::count;
use crate::redact::MASK;

/// All text copied from files into reports passes through this masker. Secrets in names and values
/// are already masked in the report, just as in the full file view.
pub(crate) struct Masker<'a> {
    /// The text displayed for the file. Secret positions are relative to this text.
    text: &'a str,
    /// Sorted, nonoverlapping byte ranges of secrets. Each range's position in the list gives the
    /// secret's number.
    secrets: &'a [Range<usize>],
}

impl<'a> Masker<'a> {
    /// Creates a masker from the original file text and the known secret ranges.
    pub(crate) fn new(text: &'a str, secrets: &'a [Range<usize>]) -> Self {
        Self { text, secrets }
    }

    /// Finds secrets that overlap the given range and preserves their numbers in the original file.
    fn over(&self, range: &Range<usize>) -> impl Iterator<Item = (usize, &Range<usize>)> {
        // The ranges are sorted and don't overlap. Find the first possible match and keep the
        // file-wide numbers so users can choose to reveal secrets.
        let first = self.secrets.partition_point(|s| s.end <= range.start);
        self.secrets[first..]
            .iter()
            .enumerate()
            .take_while(move |(_, s)| s.start < range.end)
            .map(move |(index, secret)| (first + index, secret))
    }

    /// Returns the original text in `range` with each secret replaced by a mask. Even a partial
    /// overlap gets a full mask.
    pub(crate) fn masked(&self, range: Range<usize>) -> String {
        let mut out = String::new();
        // Where the next stretch of unchanged text starts.
        let mut at = range.start;
        for (_, s) in self.over(&range) {
            // If the secret starts before the displayed range, there's no leading text to keep.
            out.push_str(self.text.get(at..s.start.max(at)).unwrap_or(""));
            out.push_str(MASK);
            at = s.end.max(at);
        }
        // Append the text after the last secret. It's empty if the secret extends beyond the range.
        out.push_str(self.text.get(at.min(range.end)..range.end).unwrap_or(""));
        out
    }

    /// Formats a configuration string for the report. The `node` records separate positions for the
    /// full literal and its contents. The parsed content is `decoded`. With no secrets, returns the
    /// parsed content. If one secret covers the entire string, returns a mask and the secret number
    /// the interface uses to request disclosure. For partial coverage, preserves the original
    /// spelling with each secret masked. Returns the text and optional number.
    pub(crate) fn string(&self, node: &Node, decoded: &str) -> (String, Option<u32>) {
        let inner = node.string_range();
        self.whole_or_part(inner, decoded)
    }

    /// Formats a number, Boolean, or `null` for the report. The `node` gives its file location and
    /// `written` gives the original text. A number under a sensitive key such as `"password":
    /// 12345678` also counts as a secret. Like a string, it gets a mask and a secret number so the
    /// raw number stays out of reports and search. Returns the text and optional number.
    pub(crate) fn literal(&self, node: &Node, written: &str) -> (String, Option<u32>) {
        self.whole_or_part(node.start..node.end, written)
    }

    /// Formats the value in `range` for the report. Returns `plain` if there are no secrets, or a
    /// mask and secret number if one secret covers the entire value. For partial coverage, returns
    /// the original spelling with each secret masked and no number.
    fn whole_or_part(&self, range: Range<usize>, plain: &str) -> (String, Option<u32>) {
        let over: Vec<(usize, &Range<usize>)> = self.over(&range).collect();
        match over.as_slice() {
            [] => (plain.to_owned(), None),
            // A single secret covers the entire range.
            [(i, s)] if s.start <= range.start && s.end >= range.end => {
                (MASK.to_owned(), Some(count(*i)))
            }
            // Only part of the value is secret. Keep the original spelling and mask each secret.
            _ => (self.masked(range), None),
        }
    }

    /// Formats a member's key for the report. Masks any overlapping secrets and otherwise uses the
    /// parsed name.
    pub(crate) fn name(&self, m: &json::Member) -> String {
        // TOML keys can be unquoted. Check the first character for a quote.
        let quoted = self
            .text
            .as_bytes()
            .get(m.name_at.start)
            .is_some_and(|c| matches!(c, b'"' | b'\''));
        // For quoted keys, check only the text between the quotes.
        let inner = if quoted {
            m.name_at.start + 1..m.name_at.end.saturating_sub(1)
        } else {
            m.name_at.clone()
        };
        if self.over(&inner).next().is_some() {
            self.masked(inner)
        } else {
            m.name.clone()
        }
    }

    /// Returns any value as written in the file with secrets masked. Used to display non-string
    /// values as text, such as objects nested in fields.
    pub(crate) fn raw(&self, node: &Node) -> String {
        self.masked(node.start..node.end)
    }
}
