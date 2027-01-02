//! The value tree used to merge settings. Each node retains its original `Node` and document, so
//! merging containers preserves every leaf's source. Readers and the settings page converter share
//! this tree. The rules never access the file system.

use super::{Document, ManagedSource, Normalized, scope};
use crate::format::json::{self, Json, Node};
use crate::model::Shape;

/// One member of an object. Masking uses the original location of the member name. The value itself
/// can come from several files.
#[derive(Clone)]
pub(crate) struct Member<'a> {
    /// The original document containing the member name. It still masks the name after the value is
    /// merged.
    pub document: Document<'a>,
    pub written: &'a json::Member,
    pub value: Value<'a>,
}

/// An effective value that retains its original source. A synthesized container still has an anchor
/// for stable IDs, but its single-source flag is false.
#[derive(Clone)]
pub(crate) struct Value<'a> {
    /// The original document for this value. A synthesized container uses the highest-priority
    /// contributor as the anchor for its ID.
    pub document: Document<'a>,
    /// The original node, which supplies the location and structural ID.
    pub node: &'a Node,
    /// Whether this original node still supplies the entire value. False means the container was
    /// synthesized or had inapplicable members filtered out.
    pub original: bool,
    /// Managed sources that supply or constrain the value of this key. Files within a source retain
    /// their existing order of precedence.
    pub(super) managed_sources: u8,
    /// The effective value when the original needs repair. Otherwise, the value comes from `node`.
    pub normalized: Option<Normalized>,
    pub members: Vec<Member<'a>>,
    pub items: Vec<Value<'a>>,
}

impl<'a> Value<'a> {
    /// Builds a tree that borrows from the original file, filtering by settings scope and trust
    /// requirements. `path` is the current key's path in the tree.
    pub(super) fn read(
        document: Document<'a>,
        node: &'a Node,
        path: &mut Vec<&'a str>,
    ) -> Option<Self> {
        if !scope::counts(document, node, path) {
            return None;
        }
        let mut value = Self {
            document,
            node,
            original: true,
            managed_sources: document.managed.map_or(0, ManagedSource::bit),
            normalized: None,
            members: Vec::new(),
            items: Vec::new(),
        };
        match &node.value {
            Json::Object(members) => {
                let members = if path == &["enabledPlugins"] {
                    super::plugin_order::members(members)
                } else {
                    json::last_members(members)
                };
                for member in members {
                    path.push(&member.name);
                    match Self::read(document, &member.value, path) {
                        Some(child) => {
                            value.original &= child.original;
                            value.members.push(Member {
                                document,
                                written: member,
                                value: child,
                            });
                        }
                        None => value.original = false,
                    }
                    path.pop();
                }
            }
            Json::Array(items) => {
                value.items = items
                    .iter()
                    .filter(|node| scope::item_counts(document, node, path))
                    .map(|node| Self::unfiltered(document, node))
                    .collect();
                value.original = value.items.len() == items.len();
            }
            _ => {}
        }
        Some(value)
    }

    /// Preserves the full structure and sources of list values without interpreting them as
    /// separate settings keys.
    fn unfiltered(document: Document<'a>, node: &'a Node) -> Self {
        let mut value = Self {
            document,
            node,
            original: true,
            managed_sources: document.managed.map_or(0, ManagedSource::bit),
            normalized: None,
            members: Vec::new(),
            items: Vec::new(),
        };
        match &node.value {
            Json::Object(members) => {
                value.members = json::last_members(members)
                    .into_iter()
                    .map(|member| Member {
                        document,
                        written: member,
                        value: Self::unfiltered(document, &member.value),
                    })
                    .collect();
            }
            Json::Array(items) => {
                value.items = items
                    .iter()
                    .map(|node| Self::unfiltered(document, node))
                    .collect();
            }
            _ => {}
        }
        value
    }

    /// Checks whether this effective subtree contains an original value from the given file.
    pub(crate) fn contains_file(&self, file: &str) -> bool {
        (self.original && self.document.file == file)
            || self
                .members
                .iter()
                .any(|member| member.value.contains_file(file))
            || self.items.iter().any(|item| item.contains_file(file))
    }

    /// Checks whether a managed source contributes to this key. Individually replaced fields bring
    /// their own sources, as when a lower-priority source sets a stricter cap for a model.
    pub(super) fn includes_managed_source(&self, source: ManagedSource) -> bool {
        self.managed_sources & source.bit() != 0
            || self
                .members
                .iter()
                .any(|member| member.value.includes_managed_source(source))
            || self
                .items
                .iter()
                .any(|item| item.includes_managed_source(source))
    }

    /// Looks up an object member by its original key name.
    pub(crate) fn get(&self, name: &str) -> Option<&Self> {
        self.members
            .iter()
            .find(|member| member.written.name == name)
            .map(|member| &member.value)
    }

    /// Looks up a value by its full path in the tree.
    pub(crate) fn at_path(&self, path: &[&str]) -> Option<&Self> {
        path.iter().try_fold(self, |value, name| value.get(name))
    }

    /// Returns the effective string, whether it comes from the original file or a fixed enum value
    /// used to repair a managed setting.
    pub(crate) fn text(&self) -> Option<&'a str> {
        match self.normalized {
            Some(Normalized::Text(text)) => Some(text),
            Some(_) => None,
            None => self.node.as_str(),
        }
    }

    /// Returns the effective boolean, or `None` if neither the repaired value nor the original is a
    /// boolean.
    pub(crate) fn boolean(&self) -> Option<bool> {
        match (self.normalized, &self.node.value) {
            (Some(Normalized::Boolean(value)), _) => Some(value),
            (None, Json::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    /// Returns the shape of the effective value. Both merging and display use it to determine the
    /// container type.
    pub(crate) fn shape(&self) -> Shape {
        match (self.normalized, &self.node.value) {
            (Some(Normalized::Boolean(_)), _) => Shape::Literal,
            (Some(Normalized::Text(_)), _) | (None, Json::String(_)) => Shape::String,
            (Some(Normalized::List), _) | (None, Json::Array(_)) => Shape::List,
            (None, Json::Object(_)) => Shape::Map,
            _ => Shape::Literal,
        }
    }

    /// Replaces the effective value and clears the original container's descendants, preserving the
    /// original node and its location in the file.
    pub(super) fn normalize(&mut self, value: Normalized) {
        self.normalized = Some(value);
        self.members.clear();
        self.items.clear();
    }

    /// Replaces the value at an existing path with another effective value. If the path is missing,
    /// fills in members from the original tree that supplies the value.
    pub(super) fn replace(&mut self, path: &[&str], value: &Self, source: &Self) {
        let Some((name, rest)) = path.split_first() else {
            *self = value.clone();
            return;
        };
        self.original = false;
        if let Some(member) = self
            .members
            .iter_mut()
            .find(|member| member.written.name == *name)
        {
            member
                .value
                .replace(rest, value, source.get(name).unwrap_or(source));
        } else if let Some(member) = source
            .members
            .iter()
            .find(|member| member.written.name == *name)
        {
            let mut added = member.clone();
            if !rest.is_empty() {
                added.value.members.clear();
                added.value.items.clear();
                added.value.original = false;
            }
            added.value.replace(rest, value, &member.value);
            self.members.push(added);
        }
    }

    /// Removes a key known to be inapplicable and marks containers along the path as synthesized.
    pub(super) fn remove(&mut self, path: &[&str]) {
        let Some((name, rest)) = path.split_first() else {
            return;
        };
        self.original = false;
        if rest.is_empty() {
            self.members.retain(|member| member.written.name != *name);
        } else if let Some(member) = self
            .members
            .iter_mut()
            .find(|member| member.written.name == *name)
        {
            member.value.remove(rest);
        }
    }
}

/// Merges values in descending order of precedence. Merges objects by key and appends lists.
/// `whole` identifies exceptions that take an entire value from one source.
pub(super) fn combine<'a, 'v>(
    values: impl IntoIterator<Item = &'v Value<'a>>,
    path: &[&str],
    managed: bool,
) -> Option<Value<'a>>
where
    'a: 'v,
{
    let mut values = values.into_iter();
    let mut value = values.next()?.clone();
    if whole(path, managed) {
        return Some(value);
    }
    for lower in values {
        // Both sources enter the normal merge. Retain the source overridden by a higher-priority
        // scalar. The early return above handles keys that take their entire value from one source.
        value.managed_sources |= lower.managed_sources;
        match (value.shape(), lower.shape()) {
            (Shape::Map, Shape::Map) => {
                value.original = false;
                for member in &lower.members {
                    if let Some(higher) = value
                        .members
                        .iter_mut()
                        .find(|seen| seen.written.name == member.written.name)
                    {
                        let mut below = path.to_vec();
                        below.push(&member.written.name);
                        if let Some(merged) =
                            combine([&higher.value, &member.value], &below, managed)
                        {
                            higher.value = merged;
                        }
                    } else {
                        value.members.push(member.clone());
                    }
                }
                if path == ["enabledPlugins"] {
                    super::plugin_order::merge(&mut value, lower);
                }
            }
            (Shape::List, Shape::List) => {
                value.original = false;
                // Append ordinary lists from lower to higher layers. In Claude Code 2.1.322, `lW`
                // keeps the first occurrence of each scalar.
                let mut combined: Vec<Value<'a>> = Vec::new();
                for item in lower.items.iter().chain(&value.items) {
                    if !combined
                        .iter()
                        .any(|seen| same_scalar(seen.node, item.node))
                    {
                        combined.push(item.clone());
                    }
                }
                value.items = combined;
            }
            _ => {}
        }
    }
    Some(value)
}

/// Takes ordered model chains and indivisible objects from one source. Managed restriction lists
/// also come entirely from the highest-priority source.
fn whole(path: &[&str], managed: bool) -> bool {
    matches!(path, ["fallbackModel" | "modelPicker" | "spellcheck"])
        || matches!(path, ["managedMcpServers" | "extraKnownMarketplaces", _])
        || (managed
            && matches!(
                path,
                ["availableModels"
                    | "allowedMcpServers"
                    | "allowedProviders"
                    | "strictKnownMarketplaces"
                    | "allowedChannelPlugins"]
            ))
        || matches!(
            path,
            ["sandbox", "credentials", "awsPairs"] | ["sandbox", "ripgrep"]
        )
}

/// Identifies duplicate scalars in a list. Objects and lists each retain their full source
/// information.
fn same_scalar(left: &Node, right: &Node) -> bool {
    match (&left.value, &right.value) {
        (Json::Null, Json::Null) => true,
        (Json::Bool(a), Json::Bool(b)) => a == b,
        (Json::Number(a), Json::Number(b)) | (Json::String(a), Json::String(b)) => a == b,
        _ => false,
    }
}
