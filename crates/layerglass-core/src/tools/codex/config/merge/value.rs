//! A value in the merged Codex configuration. Nodes borrow the original text from each layer.
//! Merging changes only object membership, so string masking and locations always come from the
//! original file. Following `merge_toml_values` in the Codex configuration loader, objects merge
//! recursively and higher layers replace lists and scalars in full. `keys.rs` handles the few
//! key-specific rules.

use super::keys;
use crate::format::json::{self, Json, Member, Node};
use crate::format::position::count;
use crate::model::ids;
use crate::model::{self, Entry, Field, Shape, Source};
use crate::reading::JsonFile;
use std::rc::Rc;

/// A merged configuration value. `children` retains the complete object or list, and `original`
/// records the file that last set this node.
#[derive(Clone)]
pub(crate) struct Value<'a> {
    /// The original file for this node, used for decoding, masking, and locating the value.
    pub original: Rc<JsonFile<'a>>,
    pub node: &'a Node,
    /// The original member. List entries and the root node have no key name.
    pub member: Option<&'a Member>,
    /// The canonical key name used for lookups after normalizing documented aliases. Location and
    /// masking still use the original member.
    name: Option<&'static str>,
    pub source: Source,
    /// Members of this container in order of first appearance, starting with the lowest layer.
    pub children: Vec<Value<'a>>,
    /// Whether this object combines several sources. A combined container has no single location.
    combined: bool,
    /// A fixed value Codex substitutes to satisfy a managed requirement. The original text doesn't
    /// contain it, so the node points to the requirement that determines it.
    fixed: Option<&'static str>,
    /// The managed requirement key used to locate the source row for a value set by `decides`.
    taken_from: Option<&'static str>,
}

impl<'a> Value<'a> {
    /// Builds a tree from a node in a parsed file. All descendants reference the same file.
    pub(crate) fn read(original: &Rc<JsonFile<'a>>, node: &'a Node, source: Source) -> Self {
        Self::read_keys(original, node, source, |_| true)
    }

    /// Selects the top-level keys to use before building the tree. Reads each retained subtree in
    /// full, with all nodes referencing the actual file.
    pub(super) fn read_keys(
        original: &Rc<JsonFile<'a>>,
        node: &'a Node,
        source: Source,
        includes: impl Fn(&str) -> bool,
    ) -> Self {
        let children = match &node.value {
            Json::Object(members) => json::last_members(members)
                .into_iter()
                .filter(|member| includes(&member.name))
                .map(|member| {
                    let mut value = Self::read(original, &member.value, source);
                    value.member = Some(member);
                    value
                })
                .collect(),
            Json::Array(items) => items
                .iter()
                .map(|node| Self::read(original, node, source))
                .collect(),
            _ => Vec::new(),
        };
        Self {
            original: Rc::clone(original),
            node,
            member: None,
            name: None,
            source,
            children,
            combined: false,
            fixed: None,
            taken_from: None,
        }
    }

    /// The managed requirement `self` determines the value of `key`. Codex uses the requirement as
    /// written or substitutes the constant value `fixed`.
    pub(super) fn decides(
        &self,
        key: &'static str,
        from: &'static str,
        fixed: Option<&'static str>,
    ) -> Self {
        let mut value = self.clone();
        value.name = Some(key);
        value.taken_from = Some(from);
        if fixed.is_some() {
            value.fixed = fixed;
            value.children.clear();
        }
        value
    }

    /// Merges objects recursively and normally replaces other values. `merge_at` handles
    /// whole-table replacements and feature switches that mix booleans and tables.
    pub(super) fn merge(&mut self, higher: Self) {
        self.merge_at(higher, &mut Vec::new());
    }

    /// Merges two values at `path`. The names in `path` run from the top level down and identify
    /// any key-specific rules.
    fn merge_at(&mut self, mut higher: Self, path: &mut Vec<&'a str>) {
        let tables = (
            self.node.members().is_some(),
            higher.node.members().is_some(),
        );
        if let Some(toggle) = keys::toggle(path) {
            // If a higher layer supplies a table over a lower layer's boolean, keep the boolean
            // unless the table sets the switch itself.
            if tables == (false, true) && self.boolean().is_some() {
                let mut switch = std::mem::replace(self, higher);
                if self.get(toggle).is_none() {
                    switch.rename(toggle);
                    self.children.insert(0, switch);
                    self.combined = true;
                }
                return;
            }
            // If a higher layer supplies a boolean over a lower layer's table, update only the
            // switch and keep the other settings.
            if tables == (true, false) && higher.boolean().is_some() {
                higher.rename(toggle);
                self.set(higher);
                self.combined = true;
                return;
            }
        }
        if tables != (true, true) || keys::replaced_whole(path) {
            *self = higher;
            return;
        }
        keys::displace(self, &higher, path);
        self.original = higher.original;
        self.node = higher.node;
        self.member = higher.member;
        self.name = higher.name;
        self.source = higher.source;
        self.combined = true;
        for child in higher.children {
            match self
                .children
                .iter_mut()
                .find(|old| keys::same_name(path, old.name(), child.name()))
            {
                Some(old) => {
                    path.push(child.name());
                    old.merge_at(child, path);
                    path.pop();
                }
                None => self.children.push(child),
            }
        }
    }

    /// Inserts a member, replacing any existing member of the same name in full.
    pub(super) fn set(&mut self, value: Self) {
        match self.get_mut(value.name()) {
            Some(old) => *old = value,
            None => self.children.push(value),
        }
    }

    /// Removes one member.
    pub fn remove(&mut self, name: &str) {
        self.children.retain(|child| child.name() != name);
    }

    /// Returns the source key recorded by `decides`, even if it matches the target key.
    pub fn taken_from(&self) -> Option<&'static str> {
        self.taken_from
    }

    /// Returns the canonical name if set, otherwise the original member name or an empty string for
    /// an unnamed node.
    pub fn name(&self) -> &'a str {
        self.name
            .unwrap_or_else(|| self.member.map_or("", |member| member.name.as_str()))
    }

    /// Replaces an official alias with the canonical name used for lookups. The original node and
    /// source remain traceable.
    pub(super) fn rename(&mut self, name: &'static str) {
        self.name = Some(name);
    }

    /// Gets a member of an object. Scalars and lists have no named members.
    pub fn get(&self, name: &str) -> Option<&Self> {
        self.node.members()?;
        self.children.iter().find(|child| child.name() == name)
    }

    /// Gets a mutable member of an object so a managed value can replace the entire entry.
    pub(super) fn get_mut(&mut self, name: &str) -> Option<&mut Self> {
        self.node.members()?;
        self.children.iter_mut().find(|child| child.name() == name)
    }

    /// Follows a sequence of member names to a descendant. Returns `None` if any level is missing.
    pub fn at(&self, names: &[&str]) -> Option<&Self> {
        names.iter().try_fold(self, |value, name| value.get(name))
    }

    /// Returns the unmasked string only for internal rule comparisons. Display uses `text` or
    /// `display`.
    pub fn as_str(&self) -> Option<&str> {
        self.fixed.or_else(|| self.node.as_str())
    }

    /// Returns the boolean configuration value, or `None` for other types.
    pub fn boolean(&self) -> Option<bool> {
        match self.node.value {
            Json::Bool(value) => Some(value),
            _ => None,
        }
    }

    /// Returns the string for display with masking from its original file.
    pub fn text(&self) -> Option<String> {
        if let Some(fixed) = self.fixed {
            return Some(fixed.to_owned());
        }
        self.original.text(Some(self.node))
    }

    /// Returns the object member's name for display, masking secrets according to the member's
    /// actual source.
    pub fn shown_name(&self) -> String {
        if let Some(name) = self.name {
            return name.to_owned();
        }
        self.member
            .map(|member| self.original.mask.name(member))
            .unwrap_or_default()
    }

    /// Converts the complete value to the report's preorder sequence. Each descendant retains its
    /// own file and line number.
    pub fn display(&self) -> model::Value {
        let mut value = self.scalar();
        self.descendants(0, &mut value.entries);
        value
    }

    /// Returns display information for the current node without its descendants.
    fn scalar(&self) -> model::Value {
        let mut value = self.original.scalar(self.node);
        if let Some(fixed) = self.fixed {
            value.shape = Shape::String;
            value.text = fixed.to_owned();
            value.secret = None;
        }
        value.count = count(self.children.len());
        if self.combined {
            value.written = None;
        }
        value
    }

    /// Appends children and their descendants in preorder. Each node's ID comes from its original
    /// file and path in the tree.
    fn descendants(&self, depth: u32, entries: &mut Vec<Entry>) {
        for child in &self.children {
            let value = child.scalar();
            entries.push(Entry {
                id: ids::id('v', &[child.original.file, &child.node.path_id]),
                depth,
                name: child.member.map(|_| child.shown_name()),
                written: value.written,
                shape: value.shape,
                text: value.text,
                secret: value.secret,
                count: value.count,
            });
            child.descendants(depth + 1, entries);
        }
    }

    /// Returns the current object's fields, skipping those already shown separately by name in the
    /// detail view.
    pub fn fields(&self, skip: &[&str]) -> Vec<Field> {
        if self.node.members().is_none() {
            return Vec::new();
        }
        self.children
            .iter()
            .filter(|child| !skip.contains(&child.name()))
            .map(|child| Field {
                ignored: None,
                name: child.shown_name(),
                value: child.display(),
            })
            .collect()
    }

    /// Checks whether the current value is a merged object so the report can indicate how it was
    /// merged.
    pub fn is_combined(&self) -> bool {
        self.combined && self.scalar().shape == Shape::Map
    }
}
