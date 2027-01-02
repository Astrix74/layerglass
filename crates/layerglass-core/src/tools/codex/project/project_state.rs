//! Determines where Codex project results belong. Items already on the tool page go in the
//! replacement list. New items go in the project's own kinds. The same configuration tree
//! determines plugin switches, which the rules layer uses to decide whether to keep items supplied
//! by plugins.

use crate::model::{Detail, Item, Kind, PluginState, PluginSwitch};

/// Separates project additions from replacements in the full results. Reuses original item IDs so
/// the project view can replace the original details directly. Omits items identical to those on
/// the user's setup page.
pub(super) fn partition(mut here: Kind, setup: &Kind, restated: &mut Vec<Item>) -> Kind {
    for item in std::mem::take(&mut here.items) {
        match setup.items.iter().find(|original| original.id == item.id) {
            None => here.items.push(item),
            Some(original) if *original != item => restated.push(item),
            Some(_) => {}
        }
    }
    here
}

/// Records a change to a setup plugin's state and any switch sources. Skips missing plugins and
/// unknown installation or configuration states.
pub(super) fn plugin_switches(here: &Kind, setup: &Kind) -> Vec<PluginSwitch> {
    here.items
        .iter()
        .filter_map(|item| {
            let Detail::Plugin(plugin) = &item.detail else {
                return None;
            };
            let original = setup.items.iter().find(|original| original.id == item.id)?;
            let Detail::Plugin(previous) = &original.detail else {
                return None;
            };
            if plugin.state == previous.state
                || matches!(
                    plugin.state,
                    PluginState::Missing
                        | PluginState::InstallationUnknown
                        | PluginState::ContextUnknown
                )
            {
                return None;
            }
            Some(PluginSwitch {
                plugin: item.id.clone(),
                on: plugin.state == PluginState::On,
                uses: plugin.switches.clone(),
            })
        })
        .collect()
}
