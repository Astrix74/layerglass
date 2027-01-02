//! Collects JSON hooks from plugins. The default file, manifest, and marketplace entry follow the
//! same source rules. Name resolution uses those rules to determine whether a configuration exists.
//! See <https://code.claude.com/docs/en/plugins/components#hooks> and plugins/manifest-reference.

use super::super::plugins::{Part, Plugin};
use crate::format::json::{self, Step};
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, Item, KindId, Source};
use crate::reading::Builder;
use crate::reading::hook_handlers::{HOOKS, Origin, PluginOrigin, Repeats, handlers};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Only a successfully parsed JSON hook configuration claims a name. An empty object still counts
/// as a valid configuration even though it has no handlers.
pub(super) fn has_config(plugin: &Plugin, b: &mut Builder) -> bool {
    let Some(root) = plugin.root_if_on() else {
        return false;
    };
    if file_has_config(&root.join("hooks/hooks.json"), b) {
        return true;
    }
    for (declared, entry) in plugin
        .manifest
        .iter()
        .map(|declared| (declared, false))
        .chain(plugin.entry.iter().map(|declared| (declared, true)))
    {
        for part in declared.parts(HOOKS, root) {
            match part {
                Part::Path(path) if !entry && file_has_config(&path, b) => return true,
                Part::Inline(node, at)
                    if node.members().is_some()
                        && (!entry || !matches!(at.last(), Some(Step::Place(_)))) =>
                {
                    return true;
                }
                _ => {}
            }
        }
    }
    false
}

/// Checks for a readable hooks object in the file. Reads through Builder so repeated lookups share
/// the scan's cache.
fn file_has_config(path: &Path, b: &mut Builder) -> bool {
    if paths::real_file(path).is_none() {
        return false;
    }
    let id = b.file(path);
    b.open(&id)
        .and_then(|opened| {
            opened.json().map(|read| {
                read.node
                    .get(HOOKS)
                    .is_some_and(|node| node.members().is_some())
            })
        })
        .unwrap_or(false)
}

/// Collects hooks from `plugin` in directory `root`. Loads hooks from both `hooks/hooks.json` and
/// the manifest (see "Hooks" in plugins/components). For each event, matcher groups in the
/// marketplace entry replace only the manifest's groups for that event (see "How entry fields
/// combine with plugin.json" in plugins/manifest-reference). Reads a file listed twice only once.
/// The setup directory `home` contains the plugin's data directory. Adds files that can't be read
/// as JSON to `unread`.
pub(super) fn plugin_handlers(
    roots: &Roots,
    home: &Path,
    plugin: &Plugin,
    root: &Path,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    // The source of a group of hooks from this plugin. The hooks file can supply an accompanying
    // `description`.
    let variables = super::super::command_variables(b, Some((root, plugin.data_dir(home))));
    let origin = |description: Option<String>| Origin {
        kind: KindId::Hooks,
        event: |_| crate::reading::hook_handlers::Event::Required,
        fields: super::fields,
        source: Source::Plugin,
        plugin: Some(PluginOrigin {
            id: &plugin.id,
            item: &plugin.item,
        }),
        variables: variables.clone(),
        exec: super::super::PATHS,
        description,
    };
    let mut repeats = Repeats::new();
    // Hook files already read.
    let mut read_files: HashSet<PathBuf> = HashSet::new();
    let mut from_default = Vec::new();
    let default = root.join("hooks/hooks.json");
    if paths::real_file(&default).is_some() {
        read_files.insert(default.clone());
        from_default = from_file(roots, &default, &origin, &mut repeats, unread, b);
    }
    let mut from_manifest = Vec::new();
    if let Some(manifest) = &plugin.manifest {
        for part in manifest.parts(HOOKS, root) {
            match part {
                Part::Path(path) => {
                    // If `insert` returns false, we've already read this file.
                    if read_files.insert(path.clone()) {
                        from_manifest.extend(from_file(
                            roots,
                            &path,
                            &origin,
                            &mut repeats,
                            unread,
                            b,
                        ));
                    }
                }
                Part::Inline(node, at) => {
                    if let Some(read) = manifest.opened.json() {
                        let origin = origin(None);
                        from_manifest.extend(handlers(
                            roots,
                            &read,
                            node,
                            &at,
                            &origin,
                            &mut repeats,
                            b,
                        ));
                    }
                }
            }
        }
    }
    let mut from_entry = Vec::new();
    if let Some(entry) = &plugin.entry {
        for part in entry.parts(HOOKS, root) {
            // Claude Code loads `hooks` in a marketplace entry only as an inline object. For a file
            // path or list, it reports "not yet supported in a marketplace entry" in `/plugin` and
            // skips the hooks (see "How entry fields combine with plugin.json" in
            // plugins/manifest-reference). Exclude objects in lists by checking whether the last
            // step in the path is a list index.
            if let Part::Inline(node, at) = part
                && !matches!(at.last(), Some(Step::Place(_)))
                && let Some(read) = entry.opened.json()
            {
                // Events in the marketplace entry.
                let replaced: HashSet<&str> = node
                    .members()
                    .map(json::last_members)
                    .unwrap_or_default()
                    .iter()
                    .map(|m| m.name.as_str())
                    .collect();
                // For these events, the entry's hooks replace the manifest's hooks.
                from_manifest.retain(|item: &Item| match &item.detail {
                    Detail::Hook(hook) => !replaced.contains(hook.event.as_str()),
                    _ => true,
                });
                let origin = origin(None);
                from_entry.extend(handlers(roots, &read, node, &at, &origin, &mut repeats, b));
            }
        }
    }
    // Follow load order, starting with the default file, then the manifest and marketplace entry.
    from_default.extend(from_manifest);
    from_default.extend(from_entry);
    from_default
}

/// Reads hooks from the file at `path`. The top-level `hooks` key contains events and can have a
/// sibling `description`. The `origin` callback uses that description to build the source for the
/// group. Files in the same plugin share `repeats`. Files that can't be read as JSON go in
/// `unread`.
fn from_file<'a>(
    roots: &Roots,
    path: &Path,
    origin: &dyn Fn(Option<String>) -> Origin<'a>,
    repeats: &mut Repeats,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    let id = b.file(path);
    unread.extend(b.is_broken(&id).then(|| id.clone()));
    let Some(opened) = b.open(&id) else {
        return Vec::new();
    };
    let Some(read) = opened.json() else {
        return Vec::new();
    };
    let Some(events) = read.node.get(HOOKS) else {
        return Vec::new();
    };
    let origin = origin(read.text(read.node.get("description")));
    let at = [Step::Name(HOOKS.to_owned())];
    handlers(roots, &read, events, &at, &origin, repeats, b)
}
