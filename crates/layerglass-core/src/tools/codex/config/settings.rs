//! A project's effective Codex settings show which row supplies each merged key, which other files
//! specify it, and which rows were excluded and why. `project.rs` passes the previously computed
//! `Effective` to `settings` to build the effective settings table on the project page.

use std::collections::HashSet;

use super::Value;
use super::layers::{Effective, Layer};
use super::merge::{keys, requirements};
use super::rows;
use crate::format::position::count;
use crate::model::{
    ConfigDomain, ConfigIgnored, ConfigKey, Detail, ExcludedSetting, Item, Kind, LayeredFile,
    MergeHow, MergedKey, ProjectSettings, SettingExclusion, Source,
};

impl Effective<'_> {
    /// Supplies the resolved configuration tree to the project page. Source cards and items that
    /// have no effect come from the original kinds. Each merged value references its actual file.
    pub(in crate::tools::codex) fn settings(&self, kinds: &[&Kind]) -> ProjectSettings {
        let items: Vec<&Item> = kinds.iter().flat_map(|kind| &kind.items).collect();
        let mut unresolved = self.files.unresolved();
        let merged = self.resolved().map_or_else(Vec::new, |root| {
            rows::value_rows(root)
                .into_iter()
                .filter_map(|(names, value)| {
                    let key = self.merged_key(root, &names, value, &items);
                    if key.is_none() && !unresolved.iter().any(|file| file == value.original.file) {
                        unresolved.push(value.original.file.to_owned());
                    }
                    key
                })
                .collect()
        });
        let layered: Vec<LayeredFile> = self
            .files
            .layers
            .iter()
            .rev()
            .map(|layer| LayeredFile {
                file: layer.file.clone(),
                source: layer.source,
            })
            .collect();
        // Each key in an untrusted project already lists the reason it has no effect. The original
        // file remains accessible from the item and "Source files". Files that fail to parse keep
        // their error cards.
        let mut untrusted_files = HashSet::new();
        let not_counted = items
            .iter()
            .filter_map(|item| {
                let Detail::ConfigKey(key) = &item.detail else {
                    return None;
                };
                let reason = key.ignored.or_else(|| self.unused_reason(item, key))?;
                if reason == ConfigIgnored::Untrusted {
                    untrusted_files.insert(item.file.as_str());
                }
                Some(ExcludedSetting {
                    item: item.id.clone(),
                    reason: SettingExclusion::Codex { reason },
                })
            })
            .collect();
        let apart: Vec<String> = kinds
            .iter()
            .flat_map(|kind| &kind.files)
            .filter(|file| {
                !untrusted_files.contains(file.as_str())
                    && !layered.iter().any(|layer| layer.file == **file)
            })
            .cloned()
            .collect();
        ProjectSettings {
            layered,
            count: if unresolved.is_empty() {
                count(merged.len())
            } else {
                0
            },
            unresolved,
            apart,
            merged,
            not_counted,
        }
    }

    /// A merged key's value, the row that supplies it, and all rows that specify it in descending
    /// order of precedence. `names` lists the names from the top level down, and `items` holds the
    /// configuration rows already built.
    fn merged_key(
        &self,
        root: &Value,
        names: &[&str],
        value: &Value,
        items: &[&Item],
    ) -> Option<MergedKey> {
        let files = self.files;
        let required = files
            .required
            .iter()
            .rev()
            .filter(|_| !files.requirements_unknown() && requirements::projects(names[0]))
            .map(|layer| (layer, ConfigDomain::Requirements));
        let ordinary = files
            .layers
            .iter()
            .rev()
            .filter(|layer| self.provides(layer, names))
            .map(|layer| (layer, ConfigDomain::Config));
        // A type change can combine the original child rows into one parent row. Source links must
        // point to a row that actually exists.
        let mut all: Vec<String> = required
            .chain(ordinary)
            .filter_map(|(layer, domain)| {
                let opened = layer.opened.as_ref()?;
                rows::source_item_id(&opened.json()?, names, domain)
            })
            .filter(|id| items.iter().any(|item| item.id == *id))
            .collect();
        let winner = files
            .source_item(value, names)
            .filter(|id| items.iter().any(|item| item.id == *id))?;
        // If the administrator's list determines this value, its row is also a source.
        if !all.contains(&winner) {
            all.insert(0, winner.clone());
        }
        let mut shown = Vec::new();
        let mut node = Some(root);
        for name in names {
            node = node.and_then(|node| node.get(name));
            shown.extend(node.map(Value::shown_name));
        }
        Some(MergedKey {
            key: shown.join("."),
            winner,
            all,
            how: if value.is_combined() {
                MergeHow::Combined
            } else {
                MergeHow::Wins
            },
            value: Some(value.display()),
        })
    }

    /// Checks whether the key at `names` in this ordinary configuration file participates in the
    /// merge.
    fn provides(&self, layer: &Layer, names: &[&str]) -> bool {
        let ignored = layer.source == Source::Project && {
            let node = layer.opened.as_ref().and_then(|opened| {
                names
                    .iter()
                    .try_fold(opened.loaded.node()?, |value, key| value.get(key))
            });
            keys::ignored_in_project(names, node, &self.broker)
        };
        layer.keys.includes(names[0])
            && !ignored
            && !self.unused.iter().any(|(key, _)| *key == names[0])
    }

    /// Returns the reason this row is unused. Considers only ordinary configuration files that
    /// participate in the merge.
    fn unused_reason(&self, item: &Item, key: &ConfigKey) -> Option<ConfigIgnored> {
        let top = item.name.split('.').next()?;
        let active = key.domain == ConfigDomain::Config
            && self
                .files
                .layers
                .iter()
                .any(|layer| layer.file == item.file && layer.keys.includes(top));
        self.unused
            .iter()
            .find(|(name, _)| active && *name == top)
            .map(|(_, reason)| *reason)
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/tools/codex/settings.rs"]
mod tests;
