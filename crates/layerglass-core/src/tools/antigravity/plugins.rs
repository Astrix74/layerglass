//! Registers each plugin's contents and checks whether it's enabled. Lists skills, agents, rules,
//! hooks, and MCP servers even for disabled plugins and marks them disabled too. Separate files
//! handle plugin status and content in standard locations. See
//! <https://antigravity.google/docs/build-plugins/> and <https://antigravity.google/docs/plugins/>.
mod contents;
mod skills;
mod switches;

use super::layers::Project;
use super::manifest::{self, Owner};
use super::sources::{Entry, Manifest, Sources};
use super::standing::Standing;
use crate::model::declaration::{Category, Reason, State};
use crate::sources::{
    Discovery, Fact,
    declarations::{Origin, described},
};
use contents::{contents, root};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use switches::switch;

pub(super) use switches::Switches;

/// A plugin whose standard content has been registered.
pub(super) struct Installed {
    /// The plugin's own manifest.
    file: usize,
    name: String,
    folder: PathBuf,
    /// Manifests in the root directory that list additional content.
    lists: Vec<Manifest>,
}

/// Evaluates each plugin, adds content from standard locations to `sources`, and records inactive
/// plugins in `standing`. The [`listed`] function expands manifests in the root directory.
pub(super) fn apply(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    standing: &mut Standing,
    switches: &Switches,
) -> Vec<Installed> {
    let mut installed = Vec::new();
    let (plugins, rest): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut sources.entries)
        .into_iter()
        .partition(|entry| entry.kind == Category::Plugins);
    sources.entries = rest;
    let mut names: BTreeMap<String, Vec<Origin>> = BTreeMap::new();
    for entry in plugins {
        let file = entry.file;
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            continue;
        }
        let Some(doc) = scan.json(file) else {
            continue;
        };
        let Some(folder) = root(scan, file) else {
            continue;
        };
        let shown = entry.local.to_string_lossy().into_owned();
        let text = |key: &str| {
            let text = doc.data.get(key).and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let name = text("name").unwrap_or_else(|| shown.clone());
        let first = (
            sources.entries.len(),
            sources.hooks.len(),
            sources.servers.len(),
        );
        let lists = match contents(scan, sources, &folder, entry.tier, file, &doc.data) {
            Ok(lists) => lists,
            Err(source) => {
                let mut fact = Fact::new(
                    Category::Plugins,
                    &name,
                    State::Invalid,
                    Reason::InvalidDeclaration,
                    doc.at(&["$schema"]),
                );
                fact.related = (source != file).then_some(source as u32);
                scan.record(file, fact);
                continue;
            }
        };

        let mut fact = Fact::new(
            Category::Plugins,
            &name,
            State::Selected,
            Reason::DeclaredHere,
            doc.at(&["name"]).field(),
        );
        fact.value = text("version").as_deref().and_then(described);
        fact.description = text("description").as_deref().and_then(described);
        standing.apply(&mut fact, sources, &entry);
        if fact.state != State::Disabled {
            switch(
                scan,
                &mut fact,
                &shown,
                &doc,
                switches,
                &sources.servers[first.2..],
            );
        }
        // Content follows the plugin's status. For projects that aren't trusted, keep the same
        // reason.
        let closed = match fact.state {
            State::Selected => None,
            State::Disabled => Some((fact.state, Reason::SwitchedOff)),
            _ => Some((fact.state, fact.reason)),
        };
        if let Some(closed) = closed {
            standing.plugins.insert(file, closed);
        }
        let plugin = Some((name.clone(), file));
        for item in &mut sources.entries[first.0..] {
            item.plugin.clone_from(&plugin);
        }
        for item in sources.hooks[first.1..].iter_mut().chain(
            sources.servers[first.2..]
                .iter_mut()
                .map(|(shared, _)| shared),
        ) {
            item.plugin.clone_from(&plugin);
        }
        scan.catalog.files[file].plugin_root = Some(folder.clone());
        let Some(at) = scan.record(file, fact) else {
            break;
        };
        if scan.fact(at).state != State::Disabled {
            names.entry(name.clone()).or_default().push(at);
        }
        installed.push(Installed {
            file,
            name,
            folder,
            lists,
        });
    }
    // Only one plugin of a given name can be enabled. Which one wins is undocumented.
    for group in names.values().filter(|group| group.len() > 1) {
        for (n, &at) in group.iter().enumerate() {
            let other = group[usize::from(n == 0)].file;
            scan.fact(at)
                .set(State::Unconfirmed, Reason::RuntimeRequired, Some(other));
            standing
                .plugins
                .insert(at.file, (State::Unconfirmed, Reason::RuntimeRequired));
        }
    }
    installed
}

/// Expands manifests in each plugin root and combines items pointing to the same file. Runs only
/// after all plugins' standard content is registered and plugins with matching names have been
/// evaluated. Also expands manifests for disabled plugins, whose content remains disabled with
/// them.
pub(super) fn listed(
    scan: &mut Discovery<'_>,
    sources: &mut Sources,
    standing: &Standing,
    project: Option<&Project>,
    installed: Vec<Installed>,
) {
    for plugin in installed {
        let owner = Owner {
            file: plugin.file,
            folder: &plugin.folder,
            scope: scan.catalog.files[plugin.file].scope,
            closed: standing.plugins.get(&plugin.file).copied(),
        };
        let first = (scan.catalog.files.len(), sources.entries.len());
        manifest::in_plugin(scan, sources, project, &plugin.lists, &owner);
        for child in &mut scan.catalog.files[first.0..] {
            child.plugin_root = Some(plugin.folder.clone());
        }
        for item in &mut sources.entries[first.1..] {
            item.plugin = Some((plugin.name.clone(), plugin.file));
        }
        sources.settle(scan, plugin.file);
    }
}
