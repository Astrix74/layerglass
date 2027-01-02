//! Resolves name conflicts for directory plugins. Under "Name conflicts" in plugins/loading,
//! marketplaces take precedence over personal directories, which take precedence over project
//! directories.

use super::{Plugin, Registry, SKILLS_DIR};
use crate::model::{PluginState, PluginSwitch};

/// Source precedence for matching names. Two marketplace plugins don't exclude each other here
/// because the official rules allow their ordinary components to coexist.
fn rank(plugin: &Plugin) -> u8 {
    if plugin.marketplace != SKILLS_DIR {
        0
    } else if !plugin.repository {
        1
    } else {
        2
    }
}

/// Keeps an enabled directory plugin's item and marks it as overridden when a higher-priority
/// source claims its name.
pub(super) fn settle(plugins: &mut [Plugin]) {
    let shadowed: Vec<bool> = plugins
        .iter()
        .map(|plugin| {
            plugin.state == PluginState::On
                && plugin.marketplace == SKILLS_DIR
                && plugins.iter().any(|other| {
                    other.state == PluginState::On
                        && other.namespace == plugin.namespace
                        && rank(other) < rank(plugin)
                })
        })
        .collect();
    for (plugin, shadowed) in plugins.iter_mut().zip(shadowed) {
        if shadowed {
            plugin.state = PluginState::Shadowed;
            plugin.asleep = false;
        }
    }
}

/// Resolves name conflicts again using project switches. A personal copy overridden on the tool
/// page may become active again, or a marketplace plugin newly enabled in the project may override
/// it. Returns changed tool page plugins to `here` and uses the same switches to filter out old
/// components so all kinds see the same result.
pub(super) fn in_project(
    here: &mut Vec<Plugin>,
    registry: &Registry,
    switches: &mut Vec<PluginSwitch>,
) {
    let mut all = registry
        .plugins
        .iter()
        .filter(|plugin| !here.iter().any(|own| own.item == plugin.item))
        .cloned()
        .collect::<Vec<_>>();
    for plugin in &mut all {
        let enabled = switches
            .iter()
            .find(|switch| switch.plugin == plugin.item)
            .map(|switch| switch.on);
        if enabled == Some(false) {
            plugin.state = PluginState::Off;
        } else if plugin.state == PluginState::Shadowed {
            plugin.state = PluginState::On;
        }
    }
    all.extend(here.iter().cloned());
    settle(&mut all);
    for plugin in all {
        if let Some(own) = here.iter_mut().find(|own| own.item == plugin.item) {
            own.state = plugin.state;
        } else if let Some(before) = registry
            .plugins
            .iter()
            .find(|before| before.item == plugin.item)
            && plugin.marketplace == SKILLS_DIR
            && before.state != plugin.state
            && matches!(plugin.state, PluginState::On | PluginState::Shadowed)
        {
            if let Some(switch) = switches
                .iter_mut()
                .find(|switch| switch.plugin == plugin.item)
            {
                switch.on = plugin.state == PluginState::On;
            } else {
                switches.push(PluginSwitch {
                    plugin: plugin.item.clone(),
                    on: plugin.state == PluginState::On,
                    uses: Vec::new(),
                });
            }
            here.push(plugin);
        }
    }
}
