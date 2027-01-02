//! Looks up settings keys, groups, and links by the spelling in the documentation or by individual
//! path segments in the file.
use super::kinds::link;
use crate::model::{Bilingual, Scope, Topic};
use serde::Deserialize;
use std::collections::HashMap;

/// The JSON structure of the settings catalog.
#[derive(Deserialize)]
struct File {
    #[serde(rename = "checked")]
    _checked: String,
    docs: Option<String>,
    topics: Vec<Group>,
    keys: Vec<Key>,
}

/// A group whose ID and bilingual name share a row in the catalog.
#[derive(Deserialize)]
struct Group {
    id: String,
    #[serde(flatten)]
    name: Bilingual,
}

/// A documented key and the path it can match in a file.
#[derive(Deserialize)]
pub(crate) struct Key {
    #[serde(rename = "key")]
    pub written: String,
    pub topic: Option<String>,
    #[serde(default)]
    pub scope: Vec<Scope>,
    anchor: Option<String>,
    #[serde(rename = "source")]
    _source: String,
    #[serde(flatten)]
    pub sentence: Bilingual,
    #[serde(skip)]
    steps: Vec<String>,
}

/// Stores keys with the same top-level name in catalog order.
#[derive(Default)]
pub(crate) struct SettingsTable {
    docs: Option<String>,
    topics: Vec<Topic>,
    keys: HashMap<String, Vec<Key>>,
}

/// Checks whether a segment in angle brackets stands for a user-defined name.
fn placeholder(step: &str) -> bool {
    step.starts_with('<') && step.ends_with('>')
}

impl Key {
    /// Marks placeholders as `true` so literal segments sort first at the same depth.
    fn pattern(&self, depth: usize) -> impl Iterator<Item = bool> {
        self.steps[..depth].iter().map(|step| placeholder(step))
    }
}

impl SettingsTable {
    /// Parses the embedded catalog. Array markers don't count as path segments.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let file: File = serde_json::from_str(text).ok()?;
        let mut keys: HashMap<String, Vec<Key>> = HashMap::new();
        for mut key in file.keys {
            key.steps = key
                .written
                .split('.')
                .map(|s| s.replace("[]", ""))
                .collect();
            let top = key.steps.first()?;
            keys.entry(if placeholder(top) {
                String::new()
            } else {
                top.clone()
            })
            .or_default()
            .push(key);
        }
        let topics = file
            .topics
            .into_iter()
            .map(|Group { id, name }| Topic { id, name })
            .collect();
        Some(Self {
            docs: file.docs,
            topics,
            keys,
        })
    }

    /// Finds keys whose paths start with the given names. Searches both the matching top-level name
    /// and top-level placeholders.
    fn matching<'a>(&'a self, names: &[&str]) -> impl Iterator<Item = &'a Key> {
        names
            .first()
            .and_then(|top| self.keys.get(*top))
            .into_iter()
            .chain(self.keys.get(""))
            .flatten()
            .filter(move |key| {
                key.steps.len() >= names.len()
                    && key
                        .steps
                        .iter()
                        .zip(names)
                        .all(|(step, name)| placeholder(step) || step == name)
            })
    }

    /// Ranks matching prefixes by fewest placeholders, then by literal matches from left to right,
    /// then by shortest full path. Returns `None` if the best match is a descendant.
    pub(crate) fn find(&self, names: &[&str]) -> Option<&Key> {
        let depth = names.len();
        let best = self.matching(names).min_by(|a, b| {
            a.pattern(depth)
                .filter(|p| *p)
                .count()
                .cmp(&b.pattern(depth).filter(|p| *p).count())
                .then_with(|| a.pattern(depth).cmp(b.pattern(depth)))
                .then_with(|| a.steps.len().cmp(&b.steps.len()))
        })?;
        (best.steps.len() == depth).then_some(best)
    }

    /// Looks up a key exactly as documented, including placeholders and array markers.
    pub(crate) fn get(&self, written: &str) -> Option<&Key> {
        let top = written.split('.').next()?.trim_end_matches("[]");
        self.keys
            .get(if placeholder(top) { "" } else { top })?
            .iter()
            .find(|key| key.written == written)
    }

    /// Checks whether the documentation lists keys deeper under this path.
    pub(crate) fn has_keys_under(&self, names: &[&str]) -> bool {
        self.matching(names)
            .any(|key| key.steps.len() > names.len())
    }

    /// Returns the first group assigned to any key under this top-level name.
    pub(crate) fn topic_of(&self, top: &str) -> Option<&str> {
        self.keys
            .get(top)?
            .iter()
            .find_map(|key| key.topic.as_deref())
    }

    /// Returns a direct link to the key when both a reference page and an anchor are available.
    pub(crate) fn link(&self, written: &str) -> Option<Bilingual> {
        Some(link(&format!(
            "{}#{}",
            self.docs.as_ref()?,
            self.get(written)?.anchor.as_ref()?
        )))
    }

    /// Lists groups in file order.
    pub(crate) fn topics(&self) -> &[Topic] {
        &self.topics
    }
}

#[cfg(test)]
#[path = "../../tests/unit/catalog/settings.rs"]
mod tests;
