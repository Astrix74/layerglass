//! Tracks installed and enabled plugins and the locations of their files. Each kind's reader gets
//! its plugin content here.
//!
//! After registering settings files, `setup` in `tools/claude/mod.rs` calls `read` to build the
//! setup's plugin `Registry`. Each kind then uses `Registry::on` to select only enabled plugins
//! with directories on this Mac. The plugins tab itself is read last in `kind.rs`. The project page
//! uses `in_project.rs` to identify plugins enabled only in this project.
//!
//! The installation record determines the plugin directory. The reader skips other cached versions
//! because they're old versions awaiting deletion. The `marketplaces/` directory lists plugins
//! available to install and is usually skipped too. Like Claude Code, the reader loads a plugin
//! directly from its marketplace directory only when the entry's `source` is a relative path and
//! there's no installation record.
//!
//! See <https://code.claude.com/docs/en/plugins/loading>,
//! <https://code.claude.com/docs/en/plugins/install>,
//! <https://code.claude.com/docs/en/plugins/manifest-reference>,
//! <https://code.claude.com/docs/en/plugins/components>, and
//! <https://code.claude.com/docs/en/settings-reference> (`enabledPlugins`).

/// Checks manifest compatibility with the installed Claude Code version.
mod compatibility;
/// Monitors, themes, and full settings bundled with a plugin.
mod components;
/// Plugins in the personal skills directory and the current project's skills directory.
mod directories;
/// Project plugin switches and plugins enabled only in this project.
mod in_project;
/// The plugins tab, with one row per plugin.
mod kind;
/// Plugin declarations in `plugin.json` and the marketplace entry.
mod manifest;
/// Determines which directory plugins can load when names match across marketplace, personal, and
/// project sources.
mod names;
/// Plugin switches, installation records, and marketplace locations from settings files and Claude
/// Code's records.
mod records;
/// Assembles a plugin from the available data and determines whether it's enabled, disabled,
/// missing, or in conflict.
mod state;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) use components::plugin_theme_items;
pub(crate) use in_project::in_project;
pub(crate) use kind::{kind, kind_in_project};
pub(crate) use manifest::{Declared, Part, inside};
pub(crate) use records::file_name;

use super::settings::Effective;
use crate::fs::paths;
use crate::model::{Lines, PluginState, Use};
use crate::reading::Builder;
use state::{Parts, plugin, wake_dependencies};

/// The `@skills-dir` source identifies plugins in personal or project skills directories (see "Find
/// where a plugin came from" in plugins/loading).
pub(crate) const SKILLS_DIR: &str = "skills-dir";

/// A plugin. Each kind's reader gets the plugin's status, directory, and declarations here.
#[derive(Clone)]
pub(crate) struct Plugin {
    /// The ID as written in settings files, `<name>@<marketplace>`.
    pub id: String,
    /// The marketplace entry name before `@`.
    pub name: String,
    /// The source marketplace or `skills-dir` after `@`.
    pub marketplace: String,
    /// The namespace for content from this plugin. Uses the manifest's `name` (see "Entry name and
    /// manifest name" in plugins/loading). Without a manifest, falls back to the marketplace entry
    /// and then to `name`.
    pub namespace: String,
    /// The item ID of the plugin's own row. Items from this plugin use it to link back to the
    /// plugin.
    pub item: String,
    /// The plugin directory, present only if it's on this Mac.
    pub root: Option<PathBuf>,
    /// The version in the installation record, falling back to the manifest.
    pub version: Option<String>,
    pub state: PluginState,
    /// The plugin has no explicit switch or is disabled only by `defaultEnabled`. It becomes
    /// enabled when a loaded plugin depends on it.
    asleep: bool,
    /// Managed settings enable this plugin and nothing can override them.
    pub forced: bool,
    /// Managed settings explicitly enable or disable this plugin. Project settings can't change
    /// that choice.
    pub by_admin: bool,
    /// The plugin comes from a project's skills directory. Each MCP server needs approval, and
    /// restrictions apply to its source files.
    pub repository: bool,
    /// The plugin's `.claude-plugin/plugin.json` manifest.
    pub manifest: Option<Declared>,
    /// The plugin's entry in the marketplace's `marketplace.json`.
    pub entry: Option<Declared>,
    /// The file ID and lines of the plugin's record in `installed_plugins.json`.
    pub record: Option<(String, Lines)>,
    /// Settings that enable or disable this plugin, with the effective one first.
    pub switches: Vec<Use>,
    /// The file ID and lines of the effective switch.
    pub switched_at: Option<(String, Lines)>,
    /// Whether the installation index and declared paths can be verified.
    checked_installation: bool,
}

impl Plugin {
    /// The two sources of plugin declarations, manifest first and marketplace entry second (see
    /// "How entry fields combine with plugin.json" in plugins/manifest-reference).
    pub(crate) fn declared(&self) -> impl Iterator<Item = &Declared> {
        self.manifest.iter().chain(&self.entry)
    }

    /// The directory that `${CLAUDE_PLUGIN_DATA}` refers to, `plugins/data/<id>` under the setup
    /// directory `home`. Replaces each character except ASCII letters, ASCII digits, `_`, and `-`
    /// with `-` (see "Reference plugin paths and store data" in plugins/components).
    pub(crate) fn data_dir(&self, home: &Path) -> PathBuf {
        let id: String = self
            .id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        home.join("plugins/data").join(id)
    }

    /// Returns the directory only if the plugin is enabled and the directory is on this Mac. Only
    /// then does the plugin's content take effect.
    pub(crate) fn root_if_on(&self) -> Option<&Path> {
        (self.state == PluginState::On)
            .then_some(self.root.as_deref())
            .flatten()
    }
}

/// The plugin registry for one setup. The project page has a separate registry for plugins enabled
/// only in that project.
pub(crate) struct Registry {
    pub plugins: Vec<Plugin>,
    /// Personal or project directories that the skills reader skips because they contain plugins.
    pub skill_folders: Vec<PathBuf>,
}

impl Registry {
    /// Returns enabled plugins with directories on this Mac, along with their paths. Each kind
    /// reads contributions only from these plugins.
    pub(crate) fn on(&self) -> impl Iterator<Item = (&Plugin, &Path)> {
        self.plugins
            .iter()
            .filter_map(|p| p.root_if_on().map(|root| (p, root)))
    }
}

/// Names to watch directly in the plugins directory. Skips Claude Code's own caches alongside them.
/// Includes both marketplace records read by `marketplaces` in `records.rs`.
pub(crate) const FOLDER_NAMES: [&str; 7] = [
    "cache",
    "flagged-plugins.json",
    "installed_plugins.json",
    "known_marketplaces.json",
    "known_marketplaces_claudeai.json",
    "marketplaces",
    "plugin-directory-bindings.json",
];

/// Records listed in "Source files" without reading their contents. One is documented in "Find
/// plugins on disk" in plugins/loading. The other was observed alongside it on 2026-11-04.
const OTHER_RECORDS: [&str; 2] = ["flagged-plugins.json", "plugin-directory-bindings.json"];

/// Reads the plugin registry for this setup. The setup directory is `home`, and `effective`
/// supplies the plugin switches resolved by the shared rules.
///
/// Includes every ID in installation records or settings switches and directories with manifests in
/// the personal skills directory (`@skills-dir`). Leaves plugins installed for a single project to
/// that project's page unless settings that apply to all projects mention them. Finally, enables
/// dependencies of enabled plugins and sorts by marketplace and name.
pub(crate) fn read(
    home: &Path,
    effective: &Effective,
    version: Option<&str>,
    b: &mut Builder,
) -> Registry {
    // Register these records only to list them in "Source files".
    for name in OTHER_RECORDS {
        let path = home.join("plugins").join(name);
        if paths::real_file(&path).is_some() {
            b.file(&path);
        }
    }
    let (mut records, checked_installation) = records::install_index(home, b);
    let mut switches = records::switches(effective, b);
    let marketplaces = records::marketplaces(home, b);
    // Collect each ID in installation records or switches once. The `BTreeSet` sorts them by name.
    let ids: BTreeSet<String> = records.keys().chain(switches.keys()).cloned().collect();
    let mut plugins: Vec<Plugin> = Vec::new();
    for id in ids {
        let Some((name, marketplace)) = id.rsplit_once('@') else {
            continue;
        };
        // Other sources load only for a single session or leave no readable records (see
        // plugins/loading). Look for plugins in skills directories below.
        if matches!(marketplace, "inline" | "synced" | SKILLS_DIR) {
            continue;
        }
        // Use `remove` to take the switch out of the map. Use the empty default if it's absent.
        let switch = switches.remove(&id).unwrap_or_default();
        let installed = records.remove(&id).unwrap_or_default();
        // If a plugin is installed only for one project and no global setting mentions it, list it
        // only on that project's page.
        if installed.every.is_none() && switch.value.is_none() {
            continue;
        }
        let record = installed.any();
        let in_market = marketplaces.get(marketplace);
        let entry = in_market.and_then(|(opened, _)| Declared::entry(opened, name));
        let root = record.as_ref().map(|r| r.path.clone()).or_else(|| {
            // Plugins with relative paths load directly from the marketplace directory without an
            // installation record (see "Enabled in project settings but not installed" in
            // plugins/loading).
            let (_, place) = in_market?;
            entry.as_ref()?.relative_source(place)
        });
        let (root, checked_installation) = state::installation(root, checked_installation);
        // Read the manifest only to inspect its declarations for now. Count it as active only when
        // the plugins tab reads the file again with its directory for an enabled plugin.
        b.idle(true);
        let manifest = root.as_deref().and_then(|root| Declared::manifest(root, b));
        b.idle(false);
        plugins.push(plugin(Parts {
            id: id.clone(),
            name: name.to_owned(),
            marketplace: marketplace.to_owned(),
            version: record.as_ref().and_then(|r| r.version.clone()),
            at: record.map(|r| r.at),
            root,
            checked_installation,
            manifest,
            entry,
            switch,
        }));
    }
    let mut directories = directories::read(
        &home.join("skills"),
        effective,
        directories::DirectoryOrigin::Personal,
        b,
    );
    plugins.append(&mut directories.plugins);
    let skill_folders = directories.skill_folders;
    wake_dependencies(&mut plugins, version);
    names::settle(&mut plugins);
    plugins.sort_by(|a, b| (&a.marketplace, &a.name).cmp(&(&b.marketplace, &b.name)));
    Registry {
        plugins,
        skill_folders,
    }
}
