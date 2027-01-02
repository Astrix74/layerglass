//! Codex hook handlers come from `hooks.json` beside each active configuration layer, inline
//! `[hooks]` in configuration files, and plugins. All sources load without replacing one another
//! (see "Where Codex looks for hooks" in <https://learn.chatgpt.com/docs/hooks>). A plugin
//! manifest's `hooks` entry replaces the default `hooks/hooks.json` (see "Plugin-bundled hooks" on
//! the same page).
//!
//! Hook review status doesn't appear here. Codex records it in `[hooks.state]`, but checking
//! whether the record still applies requires an undocumented hash.
//!
//! `tools/codex/mod.rs` calls `kind` to build the Hooks tab on the tool page.
//! `tools/codex/project.rs` calls these readers again with the project's configuration layers. The
//! two tools share `hook_handlers.rs`, which turns each handler into a row.

use std::path::Path;

/// State keys for individual hooks.
mod key;
/// Determines which hooks won't run.
mod switches;

use super::config::Effective;
use super::plugins::{Plugin, Registry, inside};
use crate::format::json::{Json, Node, Step};
use crate::fs::paths::{self, Roots};
use crate::model::{DiagnosticReason, Item, Kind, KindId, Source};
use crate::reading::command::NoShell;
use crate::reading::hook_handlers::{Event, HOOKS, Origin, PluginOrigin, Repeats, handlers};
use crate::reading::{Builder, JsonFile};
use switches::Switches;

/// Builds the tool page's Hooks tab. Reads `hooks.json` from the machine directory and the setup
/// directory (`home`), then `[hooks]` from managed requirements and active non-project layers, then
/// hooks from enabled plugins. Finally, marks hooks that won't run.
pub(super) fn kind(
    roots: &Roots,
    home: &Path,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let mut items = Vec::new();
    let mut unread = Vec::new();
    let system = roots.system_path(super::SYSTEM_FOLDER);
    for (dir, source) in [(system.as_path(), Source::Managed), (home, Source::User)] {
        let path = dir.join("hooks.json");
        if paths::real_file(&path).is_some() {
            let origin = own_origin(source, b);
            items.extend(from_file(roots, &path, &origin, &mut unread, b));
        }
    }
    // `in_project` reads each trusted project's configuration separately.
    let inline = effective
        .files
        .requirement_files()
        .map(|id| (id, Source::Managed))
        .chain(
            effective
                .files
                .active_files(HOOKS)
                .filter(|(_, source)| *source != Source::Project),
        );
    for (id, source) in inline {
        items.extend(from_config(
            roots,
            id,
            &own_origin(source, b),
            &mut unread,
            b,
        ));
    }
    for (plugin, root) in registry.on() {
        items.extend(of_plugin(roots, plugin, root, &mut unread, b));
    }
    // List disabled hooks too and mark them as unable to run.
    let switches = Switches::read(effective, b);
    for item in &mut items {
        switches.mark(item, b);
    }
    // The same file may appear more than once. Keep just one occurrence.
    unread.sort();
    unread.dedup();
    Kind {
        id: KindId::CodexHooks,
        files: Vec::new(),
        items,
        unread,
    }
}

/// Reads hooks from each trusted project layer. Each layer supplies the actual directory and the ID
/// of the file containing inline configuration. All sources share the project's effective switches.
pub(super) fn in_project<'a>(
    roots: &Roots,
    layers: impl Iterator<Item = (&'a Path, Option<&'a str>)>,
    effective: &Effective,
    b: &mut Builder,
) -> Kind {
    let mut items = Vec::new();
    let mut unread = Vec::new();
    let origin = own_origin(Source::Project, b);
    for (dir, config_file) in layers {
        let path = dir.join(".codex/hooks.json");
        if paths::real_file(&path).is_some() {
            items.extend(from_file(roots, &path, &origin, &mut unread, b));
        }
        if let Some(id) = config_file {
            items.extend(from_config(roots, id, &origin, &mut unread, b));
        }
    }
    let switches = Switches::read(effective, b);
    for item in &mut items {
        switches.mark(item, b);
    }
    Kind {
        id: KindId::CodexHooks,
        files: Vec::new(),
        items,
        unread,
    }
}

/// The shell runs ordinary hook commands with the session's environment variables. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/engine/command_runner.rs#L536-L547>.
fn own_origin(source: Source, b: &Builder) -> Origin<'static> {
    Origin {
        kind: KindId::CodexHooks,
        event,
        fields,
        source,
        plugin: None,
        description: None,
        variables: vec![
            ("HOME", Some(b.roots().home.clone())),
            (super::HOME_VARIABLE, Some(b.config_dir.clone())),
        ],
        exec: NoShell::Placeholders(&[]),
    }
}

/// Codex reads only known events. A missing handler list in a matcher group counts as an empty
/// list. See
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/protocol/src/hooks.rs#L11-L41> and
/// <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/protocol/src/hooks.rs#L143-L149>.
fn event(name: &str) -> Event {
    if super::texts::event_names().any(|event| event == name) {
        Event::Optional
    } else {
        Event::Metadata
    }
}

/// Reads inline hooks from a registered requirements or configuration file.
fn from_config(
    roots: &Roots,
    id: &str,
    origin: &Origin,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    unread.extend(b.is_broken(id).then(|| id.to_owned()));
    b.open(id)
        .as_ref()
        .and_then(|opened| opened.json())
        .map(|read| in_table(roots, &read, origin, b))
        .unwrap_or_default()
}

/// Reads hooks from one `hooks.json` file. Registers the file and adds it to `unread` if malformed.
/// `origin` identifies the source of the hooks.
fn from_file(
    roots: &Roots,
    path: &Path,
    origin: &Origin,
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
    // Only a standalone file's top-level description applies to all hooks in the file.
    let described = Origin {
        description: read.text(read.node.get("description")),
        ..origin.clone()
    };
    in_table(roots, &read, &described, b)
}

/// Codex recognizes two handler types and skips prompt and agent handlers.
fn fields(ty: &str) -> Result<&'static [&'static str], DiagnosticReason> {
    match ty {
        "command" => Ok(&["command"]),
        "mcp_tool" => Ok(&["server", "tool"]),
        "prompt" | "agent" => Err(DiagnosticReason::SkippedHook),
        _ => Err(DiagnosticReason::UnknownType),
    }
}

/// Reads the event table under the file's root node. Counts occurrences of identical handlers
/// separately in each file to give them distinct item IDs.
fn in_table(roots: &Roots, read: &JsonFile, origin: &Origin, b: &mut Builder) -> Vec<Item> {
    let Some(events) = read.node.get(HOOKS) else {
        return Vec::new();
    };
    let at = [Step::Name(HOOKS.to_owned())];
    handlers(roots, read, events, &at, origin, &mut Repeats::new(), b)
}

/// Reads hooks supplied by a plugin. The manifest's `hooks` entry replaces the default
/// `hooks/hooks.json` with a path, a list of paths, or inline hooks. Paths must start with `./` and
/// stay inside the plugin. Portable plugins have no default file, and paths to their files can't
/// pass through symbolic links (see `load_plugin_hooks` in `core-plugins/src/loader.rs` in Codex
/// 0.180.0). `root` is the plugin directory. Malformed files go into `unread`.
fn of_plugin(
    roots: &Roots,
    plugin: &Plugin,
    root: &Path,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    let mut origin = Origin {
        plugin: Some(PluginOrigin {
            id: &plugin.id,
            item: &plugin.item,
        }),
        ..own_origin(Source::Plugin, b)
    };
    // Plugin hooks provide both sets of variable names for compatibility with existing Claude Code
    // plugins. See
    // <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/hooks/src/engine/discovery.rs#L331-L339>.
    let data = plugin.data_dir(&b.config_dir);
    origin.variables.extend([
        ("PLUGIN_ROOT", Some(root.to_owned())),
        ("CLAUDE_PLUGIN_ROOT", Some(root.to_owned())),
        ("PLUGIN_DATA", data.clone()),
        ("CLAUDE_PLUGIN_DATA", data),
    ]);
    let manifest = plugin
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.hook_settings());
    let portable = plugin.manifest.as_ref().is_some_and(|m| m.portable);
    let declared = manifest.as_ref().and_then(|m| m.node.get(HOOKS));
    // Only non-portable plugins that omit `hooks` use the default `hooks/hooks.json` if present.
    let Some(declared) = declared else {
        let default = root.join("hooks/hooks.json");
        return if !portable && paths::real_file(&default).is_some() {
            from_file(roots, &default, &origin, unread, b)
        } else {
            Vec::new()
        };
    };
    // Process a list one entry at a time. Treat any other value as a single entry.
    let parts: Vec<&Node> = match &declared.value {
        Json::Array(list) => list.iter().collect(),
        _ => vec![declared],
    };
    let mut items = Vec::new();
    let mut repeats = Repeats::new();
    for (place, part) in parts.into_iter().enumerate() {
        // For a path, read the file it names.
        if let Some(path) = part.as_str().and_then(|w| inside(root, w)) {
            if paths::real_file(&path).is_some() && !(portable && through_link(root, &path)) {
                items.extend(from_file(roots, &path, &origin, unread, b));
            }
        } else if let Some(read) = manifest.as_ref() {
            // Read inline hooks from the manifest. Record their location as the manifest's `hooks`
            // field and include the index for a list entry.
            let mut at = plugin
                .manifest
                .as_ref()
                .map(|manifest| manifest.settings_path())
                .unwrap_or_default();
            at.push(Step::Name(HOOKS.to_owned()));
            if matches!(declared.value, Json::Array(_)) {
                at.push(Step::Place(place));
            }
            // An inline entry can also wrap events in `hooks`, just like a file.
            let events = part.get(HOOKS).unwrap_or(part);
            if part.get(HOOKS).is_some() {
                at.push(Step::Name(HOOKS.to_owned()));
            }
            items.extend(handlers(roots, read, events, &at, &origin, &mut repeats, b));
        }
    }
    items
}

/// Checks whether the path from the plugin directory `root` to `path` passes through a symbolic
/// link. Installation copies only actual files and directories and leaves out the contents of link
/// targets.
fn through_link(root: &Path, path: &Path) -> bool {
    path.ancestors()
        .take_while(|part| *part != root)
        .any(crate::fs::disk::is_link)
}
