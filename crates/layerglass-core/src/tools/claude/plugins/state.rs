//! Combines the installation record, switch, manifest, and marketplace entry into a `Plugin` and
//! determines its state. Enabled plugins can activate dependencies that lack a switch or are
//! disabled by default.
//!
//! The `read` function in `mod.rs` and the project page's `in_project.rs` collect these inputs and
//! pass them to `plugin`. Finally, `read` calls `wake_dependencies`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::records::Switch;
use super::{Declared, Plugin};
use crate::model::ids;
use crate::model::{Lines, PluginState, ReferenceProblem};

/// Follows transitive dependencies of enabled plugins (see `defaultEnabled` in
/// plugins/manifest-reference). Marketplace plugins without switches and directory plugins disabled
/// by default must pass [`wanted_state`] and manifest compatibility checks before they can load.
pub(super) fn wake_dependencies(plugins: &mut [Plugin], version: Option<&str>) {
    let check = |plugin: &mut Plugin| {
        if plugin.state == PluginState::On
            && let Some(node) = plugin.manifest.as_ref().and_then(Declared::node)
        {
            plugin.state = super::compatibility::state(node, version);
        }
    };
    plugins.iter_mut().for_each(check);
    loop {
        // Dependencies of enabled plugins in `<name>@<marketplace>` form.
        let needed: BTreeSet<String> = plugins
            .iter()
            .filter(|p| p.state == PluginState::On)
            .flat_map(|p| {
                p.declared()
                    .flat_map(|d| d.dependencies(&p.marketplace))
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut woke = false;
        for plugin in plugins.iter_mut() {
            if plugin.asleep && needed.contains(&plugin.id) {
                plugin.asleep = false;
                let conflict = conflicts(plugin.manifest.as_ref(), plugin.entry.as_ref());
                plugin.state = wanted_state(
                    plugin.root.as_deref(),
                    conflict,
                    plugin.checked_installation,
                );
                check(plugin);
                woke = true;
            }
        }
        if !woke {
            return;
        }
    }
}

/// The inputs needed to build a `Plugin`. Both `read` and the project page's `in_project.rs`
/// collect their own inputs and pass them to `plugin`.
pub(super) struct Parts {
    /// The plugin ID in `<name>@<marketplace>` form.
    pub(super) id: String,
    /// The part before `@`.
    pub(super) name: String,
    /// The part after `@`.
    pub(super) marketplace: String,
    pub(super) version: Option<String>,
    /// The file ID and lines of the installation record in `installed_plugins.json`.
    pub(super) at: Option<(String, Lines)>,
    pub(super) root: Option<PathBuf>,
    /// Whether the required installation records and paths have been verified.
    pub(super) checked_installation: bool,
    pub(super) manifest: Option<Declared>,
    pub(super) entry: Option<Declared>,
    pub(super) switch: Switch,
}

/// Builds a `Plugin` from `parts`. Without a switch, directory plugins use `defaultEnabled` and
/// marketplace plugins wait for a dependency. For requested plugins, [`wanted_state`] checks
/// installation and manifest conflicts.
pub(super) fn plugin(parts: Parts) -> Plugin {
    // Unpack `parts` into individual variables.
    let Parts {
        id,
        name,
        marketplace,
        version,
        at,
        root,
        checked_installation,
        manifest,
        entry,
        switch,
    } = parts;
    // Determine whether the plugin defaults to enabled when no settings file mentions it. An absent
    // `defaultEnabled` means enabled, and the marketplace entry overrides the manifest (see
    // plugins/manifest-reference).
    let by_default = entry
        .iter()
        .chain(&manifest)
        .find_map(Declared::default_enabled)
        .unwrap_or(true);
    let wanted = switch.value.unwrap_or(by_default);
    // An installation record can't substitute for `enabledPlugins`. Only directory plugins use
    // `defaultEnabled` because they have their own discovery path.
    let undeclared = marketplace != super::SKILLS_DIR && switch.value.is_none();
    let state = if undeclared {
        PluginState::NoSwitch
    } else if wanted {
        wanted_state(
            root.as_deref(),
            conflicts(manifest.as_ref(), entry.as_ref()),
            checked_installation,
        )
    } else {
        PluginState::Off
    };
    let version = version.or_else(|| manifest.as_ref().and_then(Declared::version));
    let namespace = manifest
        .as_ref()
        .or(entry.as_ref())
        .and_then(Declared::name)
        .unwrap_or_else(|| name.clone());
    Plugin {
        repository: false,
        item: ids::id('i', &["plugin", &id]),
        id,
        name,
        marketplace,
        namespace,
        root,
        version,
        state,
        // A marketplace plugin without a switch or a directory plugin with defaultEnabled:false
        // waits until a loaded plugin depends on it before becoming enabled.
        asleep: undeclared || (switch.value.is_none() && !by_default),
        forced: switch.forced,
        by_admin: switch.by_admin,
        manifest,
        entry,
        record: at,
        switches: switch.uses,
        switched_at: switch.at,
        checked_installation,
    }
}

/// Checks a requested plugin's installation before testing for a manifest conflict from
/// [`conflicts`]. Without `root`, a verified absence means "Not installed" and an unverified
/// installation stays unknown. With a directory, only a conflict blocks activation here.
fn wanted_state(root: Option<&Path>, conflict: bool, checked: bool) -> PluginState {
    match (root, conflict) {
        (None, _) if !checked => PluginState::InstallationUnknown,
        (None, _) => PluginState::Missing,
        (Some(_), true) => PluginState::Conflict,
        (Some(_), false) => PluginState::On,
    }
}

/// For an explicitly declared path, confirms that the directory is readable or definitely missing.
/// Other errors leave the installation status pending further evidence.
pub(super) fn installation(root: Option<PathBuf>, checked_index: bool) -> (Option<PathBuf>, bool) {
    let Some(root) = root else {
        return (None, checked_index);
    };
    match crate::fs::paths::reference_dir(&root) {
        Ok(_) => (Some(root), true),
        Err((
            ReferenceProblem::Missing | ReferenceProblem::BrokenLink | ReferenceProblem::WrongType,
            _,
        )) => (None, true),
        Err(_) => (None, false),
    }
}

/// Returns `true` if the plugin has a `plugin.json` and the marketplace entry conflicts with it
/// (see `Declared::conflicts_with_a_manifest`).
fn conflicts(manifest: Option<&Declared>, entry: Option<&Declared>) -> bool {
    manifest.is_some() && entry.is_some_and(Declared::conflicts_with_a_manifest)
}

/// Reuses the directory and manifest already read when a project changes a personal directory
/// plugin's switch or activates it as a dependency. Skips a fresh lookup in the installation cache.
pub(super) fn with_switch(known: &Plugin, switch: Switch) -> Plugin {
    plugin(Parts {
        id: known.id.clone(),
        name: known.name.clone(),
        marketplace: known.marketplace.clone(),
        version: known.version.clone(),
        at: known.record.clone(),
        root: known.root.clone(),
        checked_installation: known.checked_installation,
        manifest: known.manifest.clone(),
        entry: known.entry.clone(),
        switch,
    })
}
