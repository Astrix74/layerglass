//! Codex identifies plugins from configuration entries and the on-disk cache. Readers load
//! components only from enabled plugins that pass marketplace and manifest checks. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core-plugins/src/loader.rs>.

/// Portable manifests, OpenAI extensions, and connector mappings.
mod manifest;
/// Managed lists of marketplace sources.
mod marketplace;
mod version;
use gix_index::hash;
use manifest::Manifest;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::config::{Effective, Value};
use crate::fs::paths::{self, Roots};
use crate::fs::walk;
use crate::model::ids;
use crate::model::{
    self, Detail, Group, Item, Kind, KindId, PluginState, ReferenceProblem, Source, Use, UseHow,
    UseState,
};
use crate::reading::Builder;
use crate::reading::folder_tree;

/// The switch in `[plugins]` for plugins without a switch of their own.
const DEFAULT_SWITCH: &str = "_default";

/// A plugin can appear in the cache, in `[plugins]`, or in both.
pub(super) struct Plugin {
    /// The ID as written in `[plugins]`, in the form `<name>@<marketplace>`.
    pub id: String,
    /// The plugin's item ID on the Plugins tab. Items it supplies use this ID to link back to the
    /// plugin.
    pub item: String,
    /// The name before `@`.
    name: String,
    /// The marketplace after `@`.
    marketplace: String,
    pub state: PluginState,
    /// The selected cache directory, or `None` if no installed version can be identified.
    pub root: Option<PathBuf>,
    /// The open manifest file, or `None` if there is no manifest.
    pub manifest: Option<Manifest>,
    /// The effective switch or registration row, if any.
    switch: Option<Use>,
}

impl Plugin {
    /// Locates the plugin data directory by manifest format. Portable plugins use the SHA-256
    /// digest of the marketplace name, a zero byte, and the plugin name, in that order, as the
    /// directory name. See
    /// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/plugin-materialization/src/store.rs#L126-L152>.
    pub(super) fn data_dir(&self, home: &Path) -> Option<PathBuf> {
        let base = home.join("plugins/data");
        if self.manifest.as_ref().is_some_and(|m| m.portable) {
            let mut digest = hash::hasher(hash::Kind::Sha256);
            digest.update(self.marketplace.as_bytes());
            digest.update(&[0]);
            digest.update(self.name.as_bytes());
            Some(
                base.join("agent-plugins")
                    .join(digest.try_finalize().ok()?.to_string()),
            )
        } else {
            Some(base.join(format!("{}-{}", self.name, self.marketplace)))
        }
    }
}

/// All plugins recognized by a setup, sorted by ID.
pub(super) struct Registry {
    pub plugins: Vec<Plugin>,
}

impl Registry {
    /// Lists enabled plugins and their directories in ID order so each kind can read the plugin
    /// contents.
    pub(super) fn on(&self) -> impl Iterator<Item = (&Plugin, &Path)> {
        self.plugins
            .iter()
            .filter(|p| p.state == PluginState::On)
            .filter_map(|p| Some((p, p.root.as_deref()?)))
    }
}

/// Cross-checks plugin registrations, switches, and installation directories. Registered plugins
/// default to enabled. Cache-only plugins get `NoSwitch` unless the configuration or requirements
/// leave their state unknown.
pub(super) fn read(home: &Path, effective: &Effective, b: &mut Builder) -> Registry {
    let cache = home.join("plugins/cache");
    // Index each `<marketplace>/<plugin>` directory in the cache by ID. `BTreeMap` keeps the keys
    // sorted.
    let mut folders: BTreeMap<String, PathBuf> = BTreeMap::new();
    for market in walk::folders_in(&cache) {
        for plugin in walk::folders_in(&market) {
            let id = format!("{}@{}", file_name(&plugin), file_name(&market));
            folders.insert(id, plugin);
        }
    }
    let switches = written_switches(effective);
    let unknown = effective.files.requirements_unknown()
        || effective.files.config_unreadable_for("plugins")
        || effective.files.config_unreadable_for("features");
    let feature_off = effective
        .resolved()
        .and_then(|root| root.at(&["features", "plugins"]))
        .filter(|value| value.boolean() == Some(false))
        .map(|value| {
            (
                Some(false),
                Use {
                    problem: None,
                    written: None,
                    how: UseHow::Switch,
                    text: "features.plugins = false".to_owned(),
                    state: UseState::Found,
                    item: effective.files.source_item(value, &["features", "plugins"]),
                    file: Some(value.original.file.to_owned()),
                },
            )
        });
    // Include cached plugins and registrations without a cache entry.
    let mut ids: Vec<String> = folders.keys().cloned().collect();
    ids.extend(
        switches
            .keys()
            .filter(|k| !folders.contains_key(*k))
            .cloned(),
    );
    ids.sort();
    let mut plugins = Vec::new();
    for id in ids {
        // Entries without `@`, such as the `_default` switch, don't identify plugins.
        let Some((name, marketplace)) = id.split_once('@') else {
            continue;
        };
        // Prefer `local`, then look for an unambiguous highest version.
        let root = folders.get(&id).and_then(|dir| version::active(dir));
        // The default policy applies only to registered plugins. See
        // `load_plugins_from_layer_stack_with_scope` in core-plugins/src/loader.rs.
        let switch = switches.get(&id).map(|own| {
            let fallback = if own.0.is_some() {
                own
            } else {
                switches.get(DEFAULT_SWITCH).unwrap_or(own)
            };
            feature_off.as_ref().unwrap_or(fallback)
        });
        let blocked =
            switch.and_then(|_| marketplace::blocked(effective, home, b.roots(), marketplace));
        let mut state = match (switch.map(|(on, _)| on.unwrap_or(true)), &root, blocked) {
            _ if unknown => PluginState::ContextUnknown,
            (_, _, Some(reason)) => reason,
            (Some(true), None, _) if cache_absent(&cache, marketplace, name) => {
                PluginState::Missing
            }
            (Some(true), None, _) => PluginState::InstallationUnknown,
            (Some(true), Some(_), _) => PluginState::On,
            (Some(false), _, _) => PluginState::Off,
            (None, _, _) => PluginState::NoSwitch,
        };
        // A disabled plugin's manifest stays on disk but has no effect.
        b.idle(state != PluginState::On);
        let manifest = root
            .as_deref()
            .and_then(|dir| Manifest::read(dir, state == PluginState::On, b));
        b.idle(false);
        if state == PluginState::On && !manifest.as_ref().is_some_and(Manifest::valid) {
            state = PluginState::Invalid;
        }
        plugins.push(Plugin {
            item: ids::id('i', &["codexPlugin", &id]),
            name: name.to_owned(),
            marketplace: marketplace.to_owned(),
            state,
            root,
            manifest,
            switch: switch.map(|(_, written)| written.clone()),
            id,
        });
    }
    Registry { plugins }
}

/// Checks only the observed cache location. Plugin names can't contain path separators or relative
/// directory components.
fn cache_absent(cache: &Path, marketplace: &str, name: &str) -> bool {
    [marketplace, name].into_iter().all(|value| {
        Path::new(value)
            .file_name()
            .is_some_and(|part| part == value)
    }) && matches!(
        paths::reference_dir(&cache.join(marketplace).join(name)),
        Err((
            ReferenceProblem::Missing | ReferenceProblem::BrokenLink | ReferenceProblem::WrongType,
            _
        ))
    )
}

/// Returns the last path component, or an empty string if there is none.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Reads `[plugins."<name>@<marketplace>"]` in `config.toml` to find each plugin's enabled state
/// and the row that specifies it. Maps each ID to an optional switch value and a `Use` pointing to
/// the switch or registration site. Includes `_default`.
fn written_switches(effective: &Effective) -> HashMap<String, (Option<bool>, Use)> {
    let mut out = HashMap::new();
    let Some(root) = effective.resolved() else {
        return out;
    };
    let Some(table) = root.get("plugins") else {
        return out;
    };
    for value in &table.children {
        let enabled = value.get("enabled");
        let on = enabled.and_then(Value::boolean);
        let text = match enabled {
            Some(value) => format!("enabled = {}", value.display().text),
            None => format!("[plugins.\"{}\"]", value.shown_name()),
        };
        let source = enabled.unwrap_or(value);
        let mut names = vec!["plugins", value.name()];
        if enabled.is_some() {
            names.push("enabled");
        }
        out.insert(
            value.name().to_owned(),
            (
                on,
                Use {
                    problem: None,
                    written: Some(source.original.written(source.node)),
                    how: UseHow::Switch,
                    text,
                    state: UseState::Found,
                    item: effective.files.source_item(source, &names),
                    file: Some(source.original.file.to_owned()),
                },
            ),
        );
    }
    out
}

/// Builds the Plugins tab for recognized plugins with a file to display. `defined` maps files to
/// the items shown beside them in the folder tree.
pub(super) fn kind(
    roots: &Roots,
    registry: &Registry,
    defined: &HashMap<String, String>,
    b: &mut Builder,
) -> Kind {
    let items = registry
        .plugins
        .iter()
        .filter_map(|plugin| item(roots, plugin, defined, b))
        .collect();
    Kind {
        id: KindId::CodexPlugins,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Builds a plugin row with its folder tree, description, version, other manifest fields, and the
/// row that enables or disables it. Each item needs a file. Uses the manifest first, then the
/// `config.toml` containing its switch, then the first file in the directory. Omits the row if none
/// exists.
fn item(
    roots: &Roots,
    plugin: &Plugin,
    defined: &HashMap<String, String>,
    b: &mut Builder,
) -> Option<Item> {
    // A disabled plugin's directory stays on disk but has no effect.
    b.idle(plugin.state != PluginState::On);
    let folder = plugin
        .root
        .as_deref()
        .and_then(|root| folder_tree::read(roots, root, defined, b));
    b.idle(false);
    let read = plugin.manifest.as_ref().and_then(Manifest::json);
    // The description, version, and other fields from the manifest are all empty if the manifest is
    // missing.
    let (description, version, fields) = read.as_ref().map_or((None, None, Vec::new()), |r| {
        (
            r.text(r.node.get("description")),
            r.text(r.node.get("version")),
            plugin
                .manifest
                .as_ref()
                .map(Manifest::fields)
                .unwrap_or_default(),
        )
    });
    // Without a manifest, use the file containing the switch, then the first file in the directory.
    // If neither exists, there's nothing to display, so `?` returns `None`.
    let file = plugin
        .manifest
        .as_ref()
        .map(|m| m.identity.file.clone())
        .or_else(|| plugin.switch.as_ref().and_then(|s| s.file.clone()))
        .or_else(|| folder.as_ref().and_then(|f| f.first_file()))?;
    Some(Item {
        id: plugin.item.clone(),
        group: Group::Plain,
        source: Source::User,
        plugin: None,
        name: plugin.name.clone(),
        file,
        lines: None,
        detail: Detail::Plugin(model::Plugin {
            plugin_id: plugin.id.clone(),
            marketplace: plugin.marketplace.clone(),
            state: plugin.state,
            version,
            description,
            fields,
            components: Vec::new(),
            record: None,
            switches: plugin.switch.iter().cloned().collect(),
            folder,
        }),
    })
}

/// Resolves a file reference in a manifest. The path must start with `./` and stay inside the
/// plugin directory after resolving `..` (see "Plugin-bundled hooks" in
/// <https://learn.chatgpt.com/docs/hooks>). `root` is the plugin directory, and `written` is the
/// path as written. Returns `None` if the path fails either check.
pub(super) fn inside(root: &Path, written: &str) -> Option<PathBuf> {
    let rest = written.strip_prefix("./")?;
    let path = paths::normalize(&root.join(rest));
    path.starts_with(root).then_some(path)
}
