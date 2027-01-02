//! Only one plugin with a given name registers JSON hooks. Under
//! plugins/loading#hooks-when-two-enabled-plugins-share-a-name, copies enabled by the administrator
//! take precedence. The rest follow the order of first insertion into enabledPlugins. If the files
//! don't establish an order, the status stays unknown.

use std::collections::HashMap;

use crate::model::{Detail, HookOff, Item};
use crate::reading::Builder;
use crate::tools::claude::plugins::{Plugin, Registry};
use crate::tools::claude::settings::Effective;

/// Maps plugin item IDs to reasons why hooks won't run or their status is unconfirmed. Plugins
/// absent from the map can register hooks.
pub(super) struct Selection(HashMap<String, HookOff>);

impl Selection {
    /// Uses plugins loaded in this setup for the tool page.
    pub(super) fn setup(effective: &Effective, registry: &Registry, b: &mut Builder) -> Self {
        Self::read(
            effective,
            registry
                .on()
                .map(|(plugin, _)| plugin)
                .filter(|plugin| super::in_plugin::has_config(plugin, b)),
        )
    }

    /// Builds the project page by excluding tool page plugins that the project disables or
    /// replaces, then adding the copies enabled here.
    pub(super) fn project(
        effective: &Effective,
        registry: &Registry,
        here: &Registry,
        b: &mut Builder,
    ) -> Self {
        let everywhere = registry.on().map(|(plugin, _)| plugin).filter(|plugin| {
            !here.plugins.iter().any(|own| own.item == plugin.item)
                && effective
                    .get(&["enabledPlugins", &plugin.id])
                    .and_then(|value| value.boolean())
                    != Some(false)
        });
        Self::read(
            effective,
            everywhere
                .chain(here.on().map(|(plugin, _)| plugin))
                .filter(|plugin| super::in_plugin::has_config(plugin, b)),
        )
    }

    /// Groups plugins by manifest name. Selects the first copy in the known order unless a source
    /// of unknown priority could come earlier. In that case the group's status stays unknown.
    fn read<'a>(effective: &Effective, plugins: impl Iterator<Item = &'a Plugin>) -> Self {
        let order: Vec<&str> = effective
            .get(&["enabledPlugins"])
            .into_iter()
            .flat_map(|value| &value.members)
            .map(|member| member.written.name.as_str())
            .collect();
        let mut names: HashMap<&str, Vec<&Plugin>> = HashMap::new();
        for plugin in plugins {
            names.entry(&plugin.namespace).or_default().push(plugin);
        }
        let mut off = HashMap::new();
        for group in names.values().filter(|group| group.len() > 1) {
            let forced = group.iter().any(|plugin| plugin.forced);
            let candidates = group
                .iter()
                .filter(|plugin| !forced || plugin.forced)
                .copied()
                .collect::<Vec<_>>();
            let unknown = candidates
                .iter()
                .any(|plugin| !order.contains(&plugin.id.as_str()));
            let winner = (!unknown).then(|| {
                candidates
                    .iter()
                    .min_by_key(|plugin| order.iter().position(|id| *id == plugin.id))
                    .unwrap()
                    .item
                    .as_str()
            });
            for plugin in group {
                if winner != Some(plugin.item.as_str()) {
                    off.insert(
                        plugin.item.clone(),
                        if unknown {
                            HookOff::UnknownPluginOrder
                        } else {
                            HookOff::PluginNameTaken
                        },
                    );
                }
            }
        }
        Self(off)
    }

    /// Existing syntax and settings restrictions take precedence. On recalculation, `Switches`
    /// clears the old selection before the page resolves all name conflicts together.
    pub(super) fn mark(&self, item: &mut Item) -> bool {
        let Some(reason) = item
            .plugin
            .as_deref()
            .and_then(|id| self.0.get(id))
            .copied()
        else {
            return false;
        };
        if let Detail::Hook(hook) = &mut item.detail
            && hook.off.is_none()
        {
            hook.off = Some(reason);
            return true;
        }
        false
    }
}
