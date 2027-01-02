//! A parsed configuration tree for JSON and its variants, TOML, YAML, or Markdown front matter,
//! with masking, line numbers, and value formatting for the report. Readers call `Builder::open` to
//! get an `Opened`, then `Opened::json` to get a `JsonFile`.

use std::rc::Rc;

use crate::format::json::{self, Json, LineIndex, Member, Node, Step};
use crate::format::position::count;
use crate::model::{Entry, Field, Lines, Shape, Value, Written};
use crate::sources::{Loaded, Masker};

/// Shares text read during this scan so a reader can register other sources while interpreting a
/// file.
#[derive(Clone)]
pub(crate) struct Opened {
    pub file: String,
    /// The path key used to derive item IDs.
    pub key: String,
    /// The contents read, shared with `Builder`.
    pub loaded: Rc<Loaded>,
}

impl Opened {
    /// Provides fields, line numbers, and masking when parsing succeeded.
    pub(crate) fn json(&self) -> Option<JsonFile<'_>> {
        Some(JsonFile {
            file: &self.file,
            key: &self.key,
            node: self.loaded.node()?,
            mask: self.loaded.masker(),
            lines: self.loaded.lines(),
        })
    }
}

/// Reads fields and line numbers from the parse tree. Text written to the report has secrets
/// masked.
pub(crate) struct JsonFile<'a> {
    pub file: &'a str,
    /// The path key used to derive item IDs.
    pub key: &'a str,
    pub node: &'a Node,
    pub mask: Masker<'a>,
    lines: LineIndex<'a>,
}

impl JsonFile<'_> {
    /// Returns the line containing byte offset `at`, starting at 1.
    pub(crate) fn line(&self, at: usize) -> u32 {
        self.lines.line(at)
    }

    /// Counts from the name for keys and from the value itself for list entries and root values.
    pub(crate) fn lines_at(&self, path: &[Step]) -> Option<Lines> {
        match path.last() {
            Some(Step::Name(_)) => self.node.member_at(path).map(|m| self.lines_of(m)),
            _ => self.node.at(path).map(|node| self.lines_of_node(node)),
        }
    }

    /// Returns the lines a member spans, from the key's line through the line where its value ends.
    pub(crate) fn lines_of(&self, m: &Member) -> Lines {
        Lines {
            from: self.line(m.name_at.start),
            // `end` points past the value. Subtract 1 to get its last byte.
            to: self
                .line(m.value.end.saturating_sub(1))
                .max(self.line(m.name_at.start)),
        }
    }

    /// Returns the lines a value spans, from its first line through its last.
    pub(crate) fn lines_of_node(&self, node: &Node) -> Lines {
        Lines {
            from: self.line(node.start),
            to: self.line(node.end.saturating_sub(1).max(node.start)),
        }
    }

    /// Returns the value's original file ID and line range for explaining references across
    /// sources.
    pub(crate) fn written(&self, node: &Node) -> Written {
        Written {
            file: self.file.to_owned(),
            lines: self.lines_of_node(node),
        }
    }

    /// Returns the source location of an operand in a handler's argument list.
    pub(crate) fn written_argument(&self, list: Option<&Node>, index: usize) -> Option<Written> {
        let Json::Array(items) = &list?.value else {
            return None;
        };
        items.get(index).map(|node| self.written(node))
    }

    /// Returns a complete value. Scalars keep their masked text. Containers list all descendants in
    /// preorder, each with its own source.
    pub(crate) fn value(&self, node: &Node) -> Value {
        let mut value = self.scalar(node);
        self.descendants(node, 0, &mut value.entries);
        value
    }

    /// Returns display information for the node itself. `descendants` appends all descendants in
    /// one pass to avoid copying the entire subtree at every level.
    pub(crate) fn scalar(&self, node: &Node) -> Value {
        let (shape, text, secret, children) = match &node.value {
            Json::String(text) => {
                let (text, secret) = self.mask.string(node, text);
                (Shape::String, text, secret, 0)
            }
            Json::Array(items) => (Shape::List, String::new(), None, count(items.len())),
            Json::Object(members) => (
                Shape::Map,
                String::new(),
                None,
                count(json::last_members(members).len()),
            ),
            literal => {
                let text = match literal {
                    Json::Null => "null",
                    Json::Bool(true) => "true",
                    Json::Bool(false) => "false",
                    Json::Number(text) => text,
                    _ => unreachable!(),
                };
                let (text, secret) = self.mask.literal(node, text);
                (Shape::Literal, text, secret, 0)
            }
        };
        Value {
            written: Some(self.written(node)),
            shape,
            text,
            secret,
            count: children,
            entries: Vec::new(),
        }
    }

    /// Appends the current node's children to the preorder list. Objects keep only the last member
    /// with each name, and lists retain their original order.
    fn descendants(&self, node: &Node, depth: u32, entries: &mut Vec<Entry>) {
        match &node.value {
            Json::Array(items) => {
                for item in items {
                    self.entry(None, item, depth, entries);
                }
            }
            Json::Object(members) => {
                for member in json::last_members(members) {
                    self.entry(Some(self.mask.name(member)), &member.value, depth, entries);
                }
            }
            _ => {}
        }
    }

    /// Appends the child itself before its descendants. IDs derive from the file and structural
    /// path, so line breaks don't reset the expanded state in the interface.
    fn entry(&self, name: Option<String>, node: &Node, depth: u32, entries: &mut Vec<Entry>) {
        let value = self.scalar(node);
        entries.push(Entry {
            id: crate::model::ids::id('v', &[self.file, &node.path_id]),
            depth,
            name,
            written: value.written,
            shape: value.shape,
            text: value.text,
            secret: value.secret,
            count: value.count,
        });
        self.descendants(node, depth + 1, entries);
    }

    /// Reads a string with secrets masked. Returns `None` if the field is missing or has the wrong
    /// type.
    pub(crate) fn text(&self, node: Option<&Node>) -> Option<String> {
        let node = node?;
        // `.0` takes only the masked text, leaving out the index.
        node.as_str().map(|s| self.mask.string(node, s).0)
    }

    /// Lists object members as fields in written order, skipping names in `skip` and keeping only
    /// the last occurrence of each name. Masks both keys and values.
    pub(crate) fn fields(&self, node: &Node, skip: &[&str]) -> Vec<Field> {
        let Some(members) = node.members() else {
            return Vec::new();
        };
        json::last_members(members)
            .into_iter()
            .filter(|m| !skip.contains(&m.name.as_str()))
            .map(|m| Field {
                ignored: None,
                name: self.mask.name(m),
                value: self.value(&m.value),
            })
            .collect()
    }
}
