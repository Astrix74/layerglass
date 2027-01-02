//! Tracks which plugins the project's settings files enable or disable and which are enabled only
//! here.
//!
//! For each project, `project/kinds.rs` calls `in_project`. Each kind's `in_project` receives
//! `only_here` to read content from these plugins. The `switches` go in `Project.plugin_switches`,
//! where `rules::effective_kinds` uses them to determine which plugins are enabled in this project.
//!
//! See "Find where a plugin is enabled" in <https://code.claude.com/docs/en/plugins/loading> and
//! "Choose an install scope" in <https://code.claude.com/docs/en/plugins/install>.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::records::{self, Installed, Switch};
use super::{Declared, Parts, Plugin, Registry, plugin, wake_dependencies};
use crate::model::ids;
use crate::model::{self, PluginState, Source, Use};
use crate::reading::{Builder, Opened};
use crate::tools::claude::settings::{self, Effective};

/// Maps plugin IDs to installation records (see `records::installs`).
type Installs = BTreeMap<String, Installed>;
/// Maps marketplace names to the open `marketplace.json` file and marketplace directory (see
/// `records::marketplaces`).
type Marketplaces = HashMap<String, (Opened, PathBuf)>;
/// Installation records, marketplaces, and installation index status loaded on demand for the
/// project.
type Records = (Installs, Marketplaces, bool);

/// The effects of the project's settings files on plugins.
pub(crate) struct InProject {
    /// Project-specific plugin copies, including inactive ones kept for inspection.
    pub only_here: Registry,
    /// Each plugin switch in project settings except those set by the administrator.
    pub switches: Vec<model::PluginSwitch>,
}

/// Selects plugin switches from `effective` that come from project or local settings. Shared rules
/// already resolve precedence among managed, local, shared, and personal settings. The current
/// project is `dir`, the tool page's plugin registry is `registry`, and `home` locates installation
/// records. See "Find where a plugin is enabled" in plugins/loading.
pub(crate) fn in_project(
    home: &Path,
    dir: &Path,
    trusted: bool,
    effective: &Effective,
    registry: &Registry,
    version: Option<&str>,
    b: &mut Builder,
) -> InProject {
    let repo = crate::sources::repo::of(b.roots(), dir);
    let context_unknown = repo.as_ref().is_some_and(|repo| repo.root != repo.main);
    let mut candidates = vec![dir.to_path_buf()];
    if let Some(repo) = &repo
        && context_unknown
        && let Ok(relative) = dir.strip_prefix(&repo.root)
    {
        candidates.push(repo.main.join(relative));
    }
    let mut directory_plugins = Vec::new();
    let mut skill_folders = Vec::new();
    for candidate in candidates {
        let skills = candidate.join(".claude/skills");
        b.watch_names(candidate.join(".claude"), &["skills"]);
        b.watch_tree(skills.clone());
        let mut found = super::directories::read(
            &skills,
            effective,
            super::directories::DirectoryOrigin::Project {
                trusted,
                context_unknown,
            },
            b,
        );
        directory_plugins.append(&mut found.plugins);
        skill_folders.append(&mut found.skill_folders);
    }
    // For each switch, record whether it's on, whether it appears only in shared project settings,
    // and all its source locations.
    let named: BTreeMap<String, (bool, bool, Vec<Use>)> = effective
        .get(&["enabledPlugins"])
        .into_iter()
        .flat_map(|value| &value.members)
        .filter(|member| {
            matches!(
                member.value.document.source,
                Source::Project | Source::Local
            )
        })
        .filter_map(|member| {
            Some((
                member.written.name.clone(),
                (
                    member.value.boolean()?,
                    member.value.document.source == Source::Project,
                    settings::switch_uses(effective, "enabledPlugins", &member.written.name, b)
                        .into_iter()
                        .filter(|used| {
                            used.file.as_ref().is_some_and(|file| {
                                effective.documents.iter().any(|document| {
                                    document.file == file
                                        && matches!(
                                            document.source,
                                            Source::Project | Source::Local
                                        )
                                })
                            })
                        })
                        .collect(),
                ),
            ))
        })
        .collect();
    // Skip plugins with explicit project switches when activating dependencies below. The project
    // can disable plugins independently of `defaultEnabled`. The next loop handles plugins the
    // project enables, so adding them again as dependencies would duplicate rows.
    let written: Vec<String> = named.keys().cloned().collect();
    let mut switches = Vec::new();
    let mut only_here = Vec::new();
    // Read installation records and marketplaces only once, on first use.
    let mut read_again: Option<Records> = None;
    for (id, (on, shared, uses)) in named {
        let known = registry.plugins.iter().find(|p| p.id == id);
        if known.is_none() && directory_plugins.iter().any(|plugin| plugin.id == id) {
            continue;
        }
        // The project can't change an administrator's choice to enable or disable a plugin.
        if known.is_some_and(|p| p.by_admin || p.state == PluginState::Restricted) {
            continue;
        }
        // If this setup lacks the plugin, derive its ID using the same rules.
        let item = known.map_or_else(|| ids::id('i', &["plugin", &id]), |p| p.item.clone());
        switches.push(model::PluginSwitch {
            plugin: item,
            on,
            uses: uses.clone(),
        });
        // Read plugins separately when they're enabled here but aren't enabled in the setup.
        if on && known.is_none_or(|p| p.state != PluginState::On) {
            let records = records_once(&mut read_again, home, b);
            let switch = Switch {
                value: Some(true),
                forced: false,
                by_admin: false,
                at: None,
                uses,
            };
            let found = if let Some(known) =
                known.filter(|plugin| plugin.marketplace == super::SKILLS_DIR)
            {
                Some(super::state::with_switch(known, switch))
            } else {
                let downloaded = shared.then(|| home.join("plugins"));
                build(&id, switch, records, dir, downloaded.as_deref(), b)
            };
            if let Some(plugin) = found {
                only_here.push(plugin);
            }
        }
    }
    only_here.append(&mut directory_plugins);
    // Rebuild dependency candidates without explicit project switches. `wake_dependencies` can
    // activate marketplace plugins without a switch and directory plugins disabled by
    // `defaultEnabled` (see plugins/manifest-reference). Drop temporary copies that remain asleep.
    let sleeping: Vec<&str> = registry
        .plugins
        .iter()
        .filter(|p| p.asleep && !written.contains(&p.id))
        .map(|p| p.id.as_str())
        .collect();
    if !only_here.is_empty() && !sleeping.is_empty() {
        let records = records_once(&mut read_again, home, b);
        for id in sleeping {
            // Files of dependencies that stay inactive don't count as project reads. Start with an
            // inactive read. The plugins tab reads enabled plugins again later.
            b.idle(true);
            let copy = registry
                .plugins
                .iter()
                .find(|plugin| plugin.id == id && plugin.marketplace == super::SKILLS_DIR)
                .map(|known| super::state::with_switch(known, Switch::default()))
                .or_else(|| build(id, Switch::default(), records, dir, None, b));
            b.idle(false);
            only_here.extend(copy);
        }
    }
    wake_dependencies(&mut only_here, version);
    // Keep unloaded plugins in the project directory available for inspection. Omit temporary
    // copies of dependencies that stayed inactive to avoid duplicate entries.
    only_here.retain(|plugin| plugin.repository || !plugin.asleep);
    super::directories::gate(&mut only_here, trusted, context_unknown);
    super::names::in_project(&mut only_here, registry, &mut switches);
    InProject {
        only_here: Registry {
            plugins: only_here,
            skill_folders,
        },
        switches,
    }
}

/// Reads installation and marketplace records on first use and reuses the copy in `cached`. The
/// setup directory is `home`.
fn records_once<'a>(
    cached: &'a mut Option<Records>,
    home: &Path,
    b: &mut Builder,
) -> &'a mut Records {
    cached.get_or_insert_with(|| {
        let (installs, checked) = records::install_index(home, b);
        (installs, records::marketplaces(home, b), checked)
    })
}

/// Builds plugin `id` from its records. Prefers an installation for all projects and falls back to
/// one for this project (`dir`). Removes the record it uses from `installs`. Returns `None` if the
/// ID lacks `@`.
///
/// When only shared project settings enable the plugin, `downloaded` is where Claude Code downloads
/// marketplaces. Plugins from marketplaces there require installation before use and can't load
/// directly from the marketplace directory.
fn build(
    id: &str,
    switch: Switch,
    records: &mut Records,
    dir: &Path,
    downloaded: Option<&Path>,
    b: &mut Builder,
) -> Option<Plugin> {
    let (name, marketplace) = id.rsplit_once('@')?;
    let (installs, marketplaces, checked) = records;
    let record = installs
        .remove(id)
        .and_then(|installed| installed.for_project(dir));
    let in_market = marketplaces.get(marketplace);
    let entry = in_market.and_then(|(opened, _)| Declared::entry(opened, name));
    // Without an installation record, try a relative marketplace path unless `downloaded` excludes
    // that marketplace.
    let root = record.as_ref().map(|r| r.path.clone()).or_else(|| {
        let (_, place) = in_market?;
        if downloaded.is_some_and(|folder| place.starts_with(folder)) {
            return None;
        }
        entry.as_ref()?.relative_source(place)
    });
    let (root, checked_installation) = super::state::installation(root, *checked);
    let manifest = root.as_deref().and_then(|root| Declared::manifest(root, b));
    Some(plugin(Parts {
        id: id.to_owned(),
        name: name.to_owned(),
        marketplace: marketplace.to_owned(),
        version: record.as_ref().and_then(|r| r.version.clone()),
        at: record.map(|r| r.at),
        root,
        checked_installation,
        manifest,
        entry,
        switch,
    }))
}
