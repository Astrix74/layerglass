//! The actual Codex configuration layers. Ordinary configuration and managed requirements merge
//! separately. Readers and the project page share the result, which retains nodes by source. The
//! order follows the official config-basic, config-advanced, and enterprise/managed-configuration
//! guides.

use super::merge::{self, requirements};
use super::{Files, LayerKeys, Value, unused};
use crate::model::{ConfigDomain, ConfigIgnored, FileOrigin, Source};
use crate::reading::{Builder, Opened};

/// A configuration file and its layer. Malformed files keep their place in the hierarchy. A
/// successful parse retains `Opened` for consumers to borrow.
#[derive(Clone)]
pub(super) struct Layer {
    pub file: String,
    /// The registered text and parse result, absent if the file is malformed.
    pub opened: Option<Opened>,
    pub source: Source,
    pub keys: LayerKeys,
}

/// The shared result for a setup or project. `Files` retains the original files, and the merged
/// values borrow their nodes and locations.
pub(in crate::tools::codex) struct Effective<'a> {
    /// All sources registered in the current context, used to show original files and read errors.
    pub files: &'a Files,
    /// The credential broker state, computed once for this machine and inherited by all projects.
    pub(super) broker: merge::Broker,
    /// The tree combining ordinary configuration with validated values enforced by the
    /// administrator.
    resolved: Option<Value<'a>>,
    /// Managed requirements kept separately so restrictions can be applied.
    required: Option<Value<'a>>,
    /// Top-level keys left unused because of other settings and the reason for each omission.
    pub(super) unused: Vec<(&'static str, ConfigIgnored)>,
}

impl<'a> Effective<'a> {
    /// Borrows the tree of configuration values and sources shared by all consumers.
    pub fn resolved(&self) -> Option<&Value<'a>> {
        self.resolved.as_ref()
    }

    /// Borrows the managed requirements so components can read independent restrictions such as
    /// allow lists.
    pub fn required(&self) -> Option<&Value<'a>> {
        self.required.as_ref()
    }
}

impl Files {
    /// Refreshes the layers from registered files. Managed configuration takes precedence over all
    /// other layers. Unmanaged system preferences are available only for inspection.
    pub(super) fn refresh(&mut self, b: &mut Builder) {
        let mut ordinary: Vec<(&str, Source, LayerKeys)> = self
            .system
            .iter()
            .map(|id| (id.as_str(), Source::Managed, LayerKeys::All))
            .chain(
                self.user
                    .iter()
                    .map(|id| (id.as_str(), Source::User, LayerKeys::All)),
            )
            .chain(
                self.projects
                    .iter()
                    .map(|(id, keys)| (id.as_str(), Source::Project, *keys)),
            )
            .chain(
                self.managed
                    .iter()
                    .map(|id| (id.as_str(), Source::Managed, LayerKeys::All)),
            )
            .collect();
        if let Some(id) = &self.preference
            && is_forced(id, b)
        {
            ordinary.push((id, Source::Managed, LayerKeys::All));
        }
        self.layers = opened_layers(ordinary, b);
        let mut required: Vec<(&str, Source, LayerKeys)> = self
            .requirements
            .iter()
            .map(|id| (id.as_str(), Source::Managed, LayerKeys::All))
            .collect();
        if let Some(id) = &self.required_preference
            && is_forced(id, b)
        {
            required.push((id, Source::Managed, LayerKeys::All));
        }
        self.required = opened_layers(required, b);
        self.requirements_unknown = super::requirements::unknown(&self.required, b);
    }

    /// Builds a project configuration context from files whose trust has been confirmed layer by
    /// layer. The remaining original rows are still visible on the project page.
    pub(in crate::tools::codex) fn for_project(
        &self,
        projects: Vec<(String, LayerKeys)>,
        b: &mut Builder,
    ) -> Self {
        let mut files = self.clone();
        files.projects = projects;
        files.refresh(b);
        files
    }

    /// Lists ordinary sources that can supply this top-level key in ascending order of precedence.
    /// In a worktree, MCP and hooks each refer to their actual files.
    pub(in crate::tools::codex) fn active_files<'a>(
        &'a self,
        key: &'a str,
    ) -> impl Iterator<Item = (&'a str, Source)> {
        self.layers
            .iter()
            .filter(move |layer| layer.keys.includes(key))
            .map(|layer| (layer.file.as_str(), layer.source))
    }

    /// Lists effective sources of managed requirements in ascending order of precedence.
    pub(in crate::tools::codex) fn requirement_files(&self) -> impl Iterator<Item = &str> {
        self.required.iter().map(|layer| layer.file.as_str())
    }

    /// Checks whether any source used to resolve the given top-level key is unreadable.
    pub(in crate::tools::codex) fn config_unreadable_for(&self, key: &str) -> bool {
        self.layers
            .iter()
            .any(|layer| layer.keys.includes(key) && layer.opened.is_none())
    }

    /// Identifies active sources with problems that prevent confirmation of a configuration item.
    /// The original candidate values remain available to locate and investigate the problem.
    pub(super) fn unresolved(&self) -> Vec<String> {
        let mut files: Vec<String> = self
            .layers
            .iter()
            .filter(|layer| layer.opened.is_none())
            .map(|layer| layer.file.clone())
            .collect();
        if self.requirements_unknown {
            files.extend(self.required.iter().map(|layer| layer.file.clone()));
        }
        files.sort_unstable();
        files.dedup();
        files
    }

    /// Merges ordinary configuration and managed requirements separately, once each for the current
    /// context. Only validated requirements supply enforced values.
    pub(in crate::tools::codex) fn evaluate(
        &self,
        trusted: Option<&Effective>,
        version: Option<&str>,
    ) -> Effective<'_> {
        let mut config = merge::merge(
            self.layers.iter().filter_map(|layer| {
                layer
                    .opened
                    .as_ref()
                    .map(|opened| (opened, layer.source, layer.keys))
            }),
            ConfigDomain::Config,
            trusted.map(|t| &t.broker),
        );
        let required = merge::merge(
            self.required.iter().filter_map(|layer| {
                layer
                    .opened
                    .as_ref()
                    .map(|opened| (opened, layer.source, layer.keys))
            }),
            ConfigDomain::Requirements,
            None,
        );
        let known = required.as_ref().filter(|_| !self.requirements_unknown);
        let broker = trusted.map_or_else(
            || merge::Broker::read(config.as_ref(), known),
            |t| t.broker.clone(),
        );
        let unused = unused::find(&self.layers, known);
        if let Some(config) = &mut config {
            for (key, _) in &unused {
                config.remove(key);
            }
        }
        let resolved = match known {
            Some(required) => requirements::apply(config, required.clone(), |config| {
                super::values::refused(config, version).is_empty()
                    && super::values::shell_errors(self).is_empty()
            }),
            None => config,
        };
        Effective {
            files: self,
            broker,
            resolved,
            required,
            unused,
        }
    }

    /// Checks whether read errors, structural errors, or conflicting directories in the managed
    /// requirements leave the effective state unknown.
    pub(in crate::tools::codex) fn requirements_unknown(&self) -> bool {
        self.requirements_unknown
    }

    /// Returns the original configuration row that supplies the effective value. The canonical name
    /// and legacy alias share a lookup result, but clicking still takes the user to the spelling in
    /// the file.
    pub(in crate::tools::codex) fn source_item(
        &self,
        value: &Value,
        names: &[&str],
    ) -> Option<String> {
        let domain = if self
            .required
            .iter()
            .any(|layer| layer.file == value.original.file)
        {
            ConfigDomain::Requirements
        } else {
            ConfigDomain::Config
        };
        match value.taken_from() {
            Some(key) => super::rows::top_item_id(&value.original, key, domain),
            None => super::rows::source_item_id(&value.original, names, domain),
        }
    }
}

/// Preserves all sources in their original order. Malformed files still belong to their respective
/// configuration layers.
fn opened_layers(ids: Vec<(&str, Source, LayerKeys)>, b: &Builder) -> Vec<Layer> {
    ids.into_iter()
        .map(|(id, source, keys)| Layer {
            keys,
            file: id.to_owned(),
            opened: b.open(id).filter(|opened| opened.json().is_some()),
            source,
        })
        .collect()
}

/// Uses the system's forced flag to determine whether a preference belongs to managed
/// configuration.
pub(super) fn is_forced(id: &str, b: &Builder) -> bool {
    matches!(
        b.origin(id),
        Some(FileOrigin::Preference { forced: true, .. })
    )
}
