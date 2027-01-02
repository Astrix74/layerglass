//! The main configuration merged with its included files. Each value tracks its source file and
//! location, along with earlier definitions it replaced or merged with. The list uses these
//! locations to show where a setting came from. Merge rules follow
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/infra/deep-merge.ts>.
use crate::format::shape::Extent;
use crate::sources::At;
use serde_json::Value;
use std::collections::BTreeMap;

/// Where a value is defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub file: usize,
    pub at: At,
}

/// A merged value.
#[derive(Clone)]
pub(super) struct Node {
    /// The value itself.
    content: Content,
    pub place: Place,
    /// Earlier definitions in merge order. Objects contribute members and lists contribute items.
    /// Other values are replaced.
    pub earlier: Vec<Place>,
    /// How much was read. Unread content earlier in the merge can only add members. Later unread
    /// content may replace the value.
    pub extent: Extent,
}

/// The value's type. Objects and lists retain locations for each member.
#[derive(Clone)]
enum Content {
    /// The referenced file couldn't be read, so its contents are unknown.
    Unread,
    /// A string, number, boolean, or null.
    Single(Value),
    List(Vec<Node>),
    Map(BTreeMap<String, Node>),
}

impl Node {
    /// A value that can't be expanded further.
    pub(super) fn single(value: Value, place: Place) -> Self {
        Self::new(Content::Single(value), place)
    }

    /// A list.
    pub(super) fn list(items: Vec<Self>, place: Place) -> Self {
        Self::new(Content::List(items), place)
    }

    /// An object.
    pub(super) fn map(members: BTreeMap<String, Self>, place: Place) -> Self {
        Self::new(Content::Map(members), place)
    }

    /// A value defined only once.
    fn new(content: Content, place: Place) -> Self {
        Self {
            content,
            place,
            earlier: Vec::new(),
            extent: Extent::Whole,
        }
    }

    /// Content that couldn't be read.
    pub(super) fn unread(place: Place) -> Self {
        Self {
            extent: Extent::Replaceable,
            ..Self::new(Content::Unread, place)
        }
    }

    /// Checks whether any part of this value is incomplete.
    pub(super) fn partial(&self) -> bool {
        self.extent != Extent::Whole
            || match &self.content {
                Content::Unread | Content::Single(_) => false,
                Content::List(items) => items.iter().any(Self::partial),
                Content::Map(members) => members.values().any(Self::partial),
            }
    }

    /// Checks whether unread content could change member `key` or supply it if missing.
    pub(super) fn may_change(&self, key: &str) -> bool {
        match self.get(key) {
            Some(member) => member.extent == Extent::Replaceable,
            None => self.extent != Extent::Whole,
        }
    }

    /// Checks whether the value is an object.
    pub(super) fn is_map(&self) -> bool {
        matches!(self.content, Content::Map(_))
    }

    /// Merges later content into this value. Merges two objects member by member and concatenates
    /// two lists. In all other cases the later value wins.
    pub(super) fn merge(self, over: Self) -> Self {
        if matches!(over.content, Content::Unread) {
            return self.before_unread();
        }
        let unread_after = over.extent != Extent::Whole;
        let mut merged = match self.extent {
            Extent::Whole => over,
            _ => over.after_unread(),
        };
        let mut earlier = self.earlier;
        if !matches!(self.content, Content::Unread) {
            earlier.push(self.place);
        }
        earlier.append(&mut merged.earlier);
        merged.earlier = earlier;
        merged.content = match (self.content, merged.content) {
            (Content::Map(members), Content::Map(mut joined)) => {
                for (key, lower) in members {
                    let value = match joined.remove(&key) {
                        Some(upper) => lower.merge(upper),
                        None if unread_after => lower.before_unread(),
                        None => lower,
                    };
                    joined.insert(key, value);
                }
                Content::Map(joined)
            }
            (Content::List(mut items), Content::List(more)) => {
                items.extend(more);
                Content::List(items)
            }
            (_, content) => content,
        };
        merged
    }

    /// Accounts for earlier unread content. Scalars stay unchanged, but objects and lists may gain
    /// members.
    fn after_unread(mut self) -> Self {
        match &mut self.content {
            Content::Unread | Content::Single(_) => return self,
            Content::List(_) => {}
            Content::Map(members) => {
                *members = std::mem::take(members)
                    .into_iter()
                    .map(|(key, node)| (key, node.after_unread()))
                    .collect();
            }
        }
        self.extent = self.extent.max(Extent::Open);
        self
    }

    /// Accounts for later unread content that could replace the value or its members. Lists can
    /// only grow or be replaced entirely. Individual items stay unchanged.
    fn before_unread(mut self) -> Self {
        if let Content::Map(members) = &mut self.content {
            *members = std::mem::take(members)
                .into_iter()
                .map(|(key, node)| (key, node.before_unread()))
                .collect();
        }
        self.extent = Extent::Replaceable;
        self
    }

    /// One member of an object.
    pub(super) fn get(&self, key: &str) -> Option<&Self> {
        match &self.content {
            Content::Map(members) => members.get(key),
            _ => None,
        }
    }

    /// Follows the path from the outermost member inward.
    pub(super) fn at(&self, path: &[&str]) -> Option<&Self> {
        path.iter().try_fold(self, |node, key| node.get(key))
    }

    /// All object members in key order. Other types have no members.
    pub(super) fn members(&self) -> impl Iterator<Item = (&str, &Self)> {
        let members = match &self.content {
            Content::Map(members) => Some(members),
            _ => None,
        };
        members
            .into_iter()
            .flatten()
            .map(|(key, node)| (key.as_str(), node))
    }

    /// The items in a list. Other types have none.
    pub(super) fn items(&self) -> &[Self] {
        match &self.content {
            Content::List(items) => items,
            _ => &[],
        }
    }

    /// Trims whitespace from each string in the list and skips empty strings.
    pub(super) fn texts(&self) -> impl Iterator<Item = (&str, Place)> {
        self.items()
            .iter()
            .filter_map(|item| Some((item.text()?.trim(), item.place.clone())))
            .filter(|(text, _)| !text.is_empty())
    }

    /// The contents of a string.
    pub(super) fn text(&self) -> Option<&str> {
        match &self.content {
            Content::Single(value) => value.as_str(),
            _ => None,
        }
    }

    /// The boolean value of a switch.
    pub(super) fn switch(&self) -> Option<bool> {
        match &self.content {
            Content::Single(value) => value.as_bool(),
            _ => None,
        }
    }

    /// The original scalar value, including null. Objects and lists have no such value.
    pub(super) fn plain(&self) -> Option<&Value> {
        match &self.content {
            Content::Single(value) => Some(value),
            _ => None,
        }
    }

    /// Checks whether any value needs environment variable substitution at startup.
    pub(super) fn deferred(&self) -> bool {
        match &self.content {
            Content::Unread => false,
            Content::Single(value) => value.as_str().is_some_and(|s| s.contains("${")),
            Content::List(items) => items.iter().any(Self::deferred),
            Content::Map(members) => members.values().any(Self::deferred),
        }
    }

    /// Returns the contents without locations for format checks. Represents unread content as an
    /// empty object.
    pub(super) fn value(&self) -> Value {
        match &self.content {
            Content::Unread => Value::Object(Default::default()),
            Content::Single(value) => value.clone(),
            Content::List(items) => Value::Array(items.iter().map(Self::value).collect()),
            Content::Map(members) => Value::Object(
                members
                    .iter()
                    .map(|(key, node)| (key.clone(), node.value()))
                    .collect(),
            ),
        }
    }
}
