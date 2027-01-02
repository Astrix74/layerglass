//! Shared rules for Claude Code settings. The scan passes each parsed settings document and its
//! source here first. Readers query the effective values, and the settings page turns the same
//! result into masked values and their sources. The rules borrow the parse trees until the scan
//! ends. See the official settings, managed-settings, and settings-reference pages.

/// Managed restrictions on user and project customizations by kind and conditions for loading
/// Skills directory plugins.
pub(crate) mod customization;
/// Rules for individual managed environment variables and groups of credential variables.
mod environment;
/// Selects stricter values across sources and ordinary settings layers.
mod locks;
/// Rules for selecting managed sources and tightening restrictions across them.
mod managed;
/// Only lists supplied by the administrator count when the corresponding managed switch is on.
mod managed_only;
/// Model lists and the per-model and top-level `effortLevel` settings.
mod models;
/// Plugin switches preserve the order in which properties first enter the JavaScript object.
mod plugin_order;
/// Paths for which repository settings can restore read access in the sandbox.
mod read_paths;
/// Defines which restrictions repository settings can tighten and which they can't relax.
mod repository;
/// Settings scope and directory trust determine which values count.
mod scope;
/// Repairs or removes invalid managed values according to the documented rules.
mod validation;
/// A value tree borrowed from the original file and a merge that preserves sources.
mod values;

use crate::format::json::Node;
use crate::model::{SettingExclusion, SettingTrust, Source};
use std::collections::HashMap;

pub(crate) use repository::counts as counts_in_repository;
pub(crate) use scope::requires_trust;

pub(crate) use validation::{Normalized, valid_text};
pub(crate) use values::{Member, Value};

/// Sources of managed settings on this machine. Files in a group merge first, then sources compete
/// in the order listed here. See
/// <https://code.claude.com/docs/en/managed-settings#how-claude-code-combines-managed-sources>.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ManagedSource {
    /// The local cache of remote policy.
    RemoteCache,
    Mdm,
    /// managed-settings.json and the files in managed-settings.d sorted by name.
    FileGroup,
}

impl ManagedSource {
    /// Assigns one bit to each of the three managed sources so a merge can track all sources it
    /// actually considers.
    fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

/// One settings document used in resolution. Borrows text and `Node` values from the scan's
/// `Opened`.
#[derive(Clone, Copy)]
pub(crate) struct Document<'a> {
    /// The global configuration supplies only legacy settings.
    pub legacy: bool,
    /// Git tracking status of local settings, used only for repository read and write restrictions.
    pub tracking: SettingTrust,
    /// The file ID used to show the source and reopen the file.
    pub file: &'a str,
    /// The stable key for the file's source, also used in settings item IDs.
    pub key: &'a str,
    pub source: Source,
    /// The specific source of the managed layer, or `None` for other layers.
    pub managed: Option<ManagedSource>,
    /// The order within a layer or managed source. Later files take precedence.
    pub order: usize,
    /// Whether the project or local settings meet their own trust requirements.
    pub trust: SettingTrust,
    /// Whether the working directory or one of its ancestors is trusted. The auto memory directory
    /// follows the workspace trust rules for hooks.
    pub covered: bool,
    /// The complete parse tree of the original file. For duplicate keys, the last value wins.
    pub node: &'a Node,
}

/// The result of resolving settings once. Keeps the managed result separate because rules for hooks
/// and other features need to distinguish the administrator's own switches.
pub(crate) struct Effective<'a> {
    /// Original documents in descending order of precedence, used to explain where values come
    /// from.
    pub documents: Vec<Document<'a>>,
    /// The result of processing all managed sources.
    pub managed: Option<Value<'a>>,
    /// The combined result of managed, local, project, and user settings.
    pub values: Option<Value<'a>>,
    /// Original values excluded by validation or blocked by other keys, indexed by file ID and byte
    /// offset within the file.
    rejected: Rejections<'a>,
}

/// Several files can specify the same key. Each result belongs to one occurrence of the original
/// value.
pub(super) type Rejections<'a> = HashMap<(&'a str, usize), SettingExclusion>;

impl<'a> Effective<'a> {
    /// Looks up the effective value by its path in the tree. Each segment retains the original key
    /// name, including any dots.
    pub(crate) fn get(&self, path: &[&str]) -> Option<&Value<'a>> {
        self.values.as_ref()?.at_path(path)
    }

    /// Returns the reason an original value has no effect. First checks whether validation removed
    /// it or another key blocked it. For managed files, then checks the result of source selection.
    pub(crate) fn exclusion(
        &self,
        document: Document<'_>,
        path: &[&str],
        node: &Node,
    ) -> Option<SettingExclusion> {
        if document.managed.is_some() && matches!(node.value, crate::format::json::Json::Null) {
            return Some(SettingExclusion::ManagedNull);
        }
        if let Some(reason) = self.rejected.get(&(document.file, node.start)) {
            return Some(reason.clone());
        }
        let source = document.managed?;
        // Even if an ordinary layer supplies the same key, keep values excluded by managed source
        // selection out of the source list.
        let selected = self
            .managed
            .as_ref()
            .and_then(|value| value.at_path(path))
            .is_some_and(|value| value.includes_managed_source(source));
        (!selected).then_some(SettingExclusion::SourceNotSelected)
    }

    /// Looks up a boolean setting. Returns `None` if the key is missing or has the wrong type.
    pub(crate) fn boolean(&self, key: &str) -> Option<bool> {
        self.get(&[key])?.boolean()
    }

    /// Looks up a string setting. Returns `None` if the key is missing or has the wrong type. The
    /// core uses the result to decide what to read. Display still goes through the file's masker.
    pub(crate) fn text(&self, key: &str) -> Option<&str> {
        self.get(&[key])?.text()
    }

    /// Checks whether the given settings path retains content from this file. Readers that combine
    /// sources, such as the hook reader, use this to filter the original files.
    pub(crate) fn contributes(&self, file: &str, path: &[&str]) -> bool {
        self.get(path)
            .is_some_and(|value| value.contains_file(file))
    }

    /// Returns the effective list of strings in merged order.
    pub(crate) fn strings(&self, key: &str) -> Vec<&str> {
        self.get(&[key])
            .into_iter()
            .flat_map(|value| &value.items)
            .filter_map(Value::text)
            .collect()
    }

    /// Looks up the administrator's own boolean setting for managed hooks and locks that only
    /// administrators can set.
    pub(crate) fn managed_boolean(&self, key: &str) -> Option<bool> {
        self.managed.as_ref()?.get(key)?.boolean()
    }
}

/// Resolves a set of settings. Builds the managed layer first, then merges settings in the usual
/// layer order. Finally, applies restrictions across layers and rules for individual models. See
/// <https://code.claude.com/docs/en/settings#settings-precedence>.
pub(crate) fn resolve<'a>(
    mut documents: Vec<Document<'a>>,
    directories: Option<(&std::path::Path, &std::path::Path)>,
) -> Effective<'a> {
    documents.sort_by_key(|document| {
        (
            rank(document.source),
            document.managed,
            std::cmp::Reverse(document.order),
        )
    });
    let mut rejected = Rejections::new();
    let managed = managed::resolve(&documents, &mut rejected);
    let mut layers: Vec<Value<'_>> = managed.iter().cloned().collect();
    layers.extend(
        documents
            .iter()
            .filter(|document| document.source != Source::Managed)
            .filter_map(|document| Value::read(*document, document.node, &mut Vec::new())),
    );
    repository::limit_sandbox(&mut layers, &mut rejected, directories);
    let mut values = values::combine(layers.iter(), &[], false);
    if let Some(value) = &mut values {
        managed::across_scopes(value, &layers, &mut rejected);
        models::resolve(value, &layers);
    }
    Effective {
        documents,
        managed,
        values,
        rejected,
    }
}

/// Ranks ordinary Claude settings layers. Lower numbers take precedence.
pub(crate) fn rank(source: Source) -> usize {
    match source {
        Source::Managed => 0,
        Source::Local => 1,
        Source::Project => 2,
        Source::User => 3,
        _ => 4,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/unit/tools/claude/settings_rules.rs"]
mod tests;
