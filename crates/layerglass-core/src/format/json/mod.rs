//! JSON, JSONC, and JSON5 share a tree that preserves byte offsets in the source and duplicate
//! keys. Strict JSON follows RFC 8259 and represents lone UTF-16 surrogates with the replacement
//! character. See <https://spec.json5.org/> for JSON5 extensions.

mod parser;
mod scalars;
mod syntax;
#[cfg(test)]
#[path = "../../../tests/unit/format/json.rs"]
mod tests;

use std::borrow::Cow;
use std::ops::Range;

use crate::model::ParseErrorCode as Code;
pub(crate) use parser::{parse, parse_as};
pub(crate) use syntax::{comment_end, identifier, space_char};

/// A value in the tree and its position in the text.
pub(crate) struct Node {
    /// The ID of the structural path from the document root to this node. The shared parser entry
    /// point fills it in once the tree is complete.
    pub path_id: String,
    /// The range of the string's contents, excluding quotes or block indicators. Other values have
    /// `None`.
    pub string_span: Option<Range<usize>>,
    /// The offset of the value's first byte, starting at the opening quote for strings.
    pub start: usize,
    /// The offset just past the value's last byte, so `start..end` covers exactly this value.
    pub end: usize,
    pub value: Json,
}

/// The kind of value represented by a JSON node.
pub(crate) enum Json {
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number in its original notation so the report can display it as written.
    Number(String),
    String(String),
    Array(Vec<Node>),
    /// Object members in source order, including duplicate keys.
    Object(Vec<Member>),
}

/// An object member consisting of a key and its value.
pub(crate) struct Member {
    pub name: String,
    /// The key's range in the text, including both quotes. TOML keys can be unquoted.
    pub name_at: Range<usize>,
    pub value: Node,
}

/// The byte offset and cause of a parse failure, including resource limits. `Copy` lets the parser
/// reuse an error value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Error {
    /// The byte offset of the error.
    pub at: usize,
    /// The reason code the interface uses to explain the error in English or Chinese.
    pub code: Code,
}

impl Node {
    /// Returns the range of the string's contents in the source. Each format's parser handles its
    /// own quotes and block indicators.
    pub(crate) fn string_range(&self) -> Range<usize> {
        self.string_span.clone().unwrap_or(self.start..self.end)
    }

    /// Registers structural paths for this tree. Hashing one level at a time keeps IDs stable when
    /// line numbers or values change and avoids copying full ancestor key names.
    pub(crate) fn identify(&mut self, path_id: String) {
        self.path_id = path_id;
        match &mut self.value {
            Json::Object(members) => {
                for member in members {
                    member.value.identify(crate::model::ids::id(
                        'n',
                        &[&self.path_id, "key", &member.name],
                    ));
                }
            }
            Json::Array(items) => {
                for (index, item) in items.iter_mut().enumerate() {
                    item.identify(crate::model::ids::id(
                        'n',
                        &[&self.path_id, "index", &index.to_string()],
                    ));
                }
            }
            _ => {}
        }
    }

    /// Returns the object's members or `None` if the value isn't an object.
    pub(crate) fn members(&self) -> Option<&[Member]> {
        match &self.value {
            Json::Object(members) => Some(members),
            _ => None,
        }
    }

    /// Returns the string's contents or `None` if the value isn't a string.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match &self.value {
            Json::String(s) => Some(s),
            _ => None,
        }
    }

    /// Looks up a member's value by key. If the key occurs twice, the last occurrence wins, as in
    /// `JSON.parse`.
    pub(crate) fn get(&self, name: &str) -> Option<&Node> {
        // Search backward so the first match is the last occurrence.
        self.members()?
            .iter()
            .rev()
            .find(|m| m.name == name)
            .map(|m| &m.value)
    }
}

/// One step by member name or zero-based array index. `Defined` in `reading/definitions.rs` stores
/// a path from the root so the reader can find a definition again when its byte offset changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Name(String),
    Place(usize),
}

impl Node {
    /// Follows the names and array indices in the source one step at a time. An empty path returns
    /// the root value.
    pub(crate) fn at(&self, path: &[Step]) -> Option<&Node> {
        path.iter()
            .try_fold(self, |node, step| match (step, &node.value) {
                (Step::Name(name), _) => node.get(name),
                (Step::Place(n), Json::Array(items)) => items.get(*n),
                _ => None,
            })
    }

    /// Returns the member at the end of the path. The last step must be a name.
    pub(crate) fn member_at(&self, path: &[Step]) -> Option<&Member> {
        // Separate the last step from the preceding steps.
        let (last, above) = path.split_last()?;
        let node = self.at(above)?;
        let Step::Name(name) = last else {
            return None;
        };
        // Take the last member with this name.
        node.members()?.iter().rev().find(|m| &m.name == name)
    }
}

/// Returns the effective members of an object in source order. For repeated keys, keeps only the
/// last occurrence in its original position.
pub(crate) fn last_members(members: &[Member]) -> Vec<&Member> {
    let mut seen = std::collections::HashSet::new();
    // Work backward, keeping each name the first time we see it (when `insert` returns `true`),
    // then restore the original order.
    let mut out: Vec<&Member> = members
        .iter()
        .rev()
        .filter(|m| seen.insert(m.name.as_str()))
        .collect();
    out.reverse();
    out
}

/// Uses recorded line starts to convert byte offsets to line numbers and UTF-16 columns, both
/// starting at 1.
pub(crate) struct LineIndex<'a> {
    text: &'a str,
    /// The byte offsets of line starts in ascending order.
    starts: Cow<'a, [usize]>,
}

/// Returns the byte offsets of line starts in `text`. The first line starts at 0 and each
/// subsequent line starts at the byte after a `\n`.
pub(crate) fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

impl<'a> LineIndex<'a> {
    /// Scans `text` once for line starts. Used for one or two position lookups.
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            starts: Cow::Owned(line_starts(text)),
        }
    }

    /// Reuses previously counted lines. `starts` is the result of calling [`line_starts`] on the
    /// same `text`.
    pub(crate) fn counted(text: &'a str, starts: &'a [usize]) -> Self {
        Self {
            text,
            starts: Cow::Borrowed(starts),
        }
    }

    /// Returns the line number at byte offset `at`, counting from 1.
    pub(crate) fn line(&self, at: usize) -> u32 {
        crate::format::position::count(self.starts.partition_point(|&s| s <= at))
    }

    /// Returns the column at byte offset `at`, counting UTF-16 code units from 1 on that line.
    pub(crate) fn column(&self, at: usize) -> u32 {
        let line = self.line(at) as usize;
        // Find the byte offset of the start of this line.
        let start = self
            .starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0);
        // Count the UTF-16 code units from the start of the line to `at` and add 1.
        crate::format::position::utf16(self.text.get(start..at).unwrap_or("")) + 1
    }
}
