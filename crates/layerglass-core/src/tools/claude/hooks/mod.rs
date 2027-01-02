//! Hook handlers from settings, plugins, and component front matter. Hooks from front matter
//! indicate when they register with their component.
//!
//! The `setup` function in `tools/claude/mod.rs` calls `kind`. When reading a project,
//! `project/kinds.rs` calls `in_project` and `restated_in_project`. Claude Code and Codex share
//! `hook_handlers.rs`, which turns an event, matcher group, and handler into a row. The logic in
//! `switches.rs` determines whether the hook runs.
//!
//! See <https://code.claude.com/docs/en/hooks> ("Hook locations", "Hook handler fields", "Exec form
//! and shell form", and "Reference scripts by path"),
//! <https://code.claude.com/docs/en/plugins/components> ("Hooks"), and
//! <https://code.claude.com/docs/en/plugins/manifest-reference> (`hooks` and "How entry fields
//! combine with plugin.json").

/// Front matter hooks that register when a skill or subagent is used.
mod conditional;
/// JSON hooks from a plugin's default file, manifest, and marketplace entry.
mod in_plugin;
/// Registration order for JSON hooks from plugins with the same name.
mod plugin_names;
/// Settings that determine whether a hook runs.
mod switches;

use std::path::Path;

use super::plugins::Registry;
use super::settings::{Effective, Files, ProjectFiles};
use crate::format::json::Step;
use crate::fs::paths::Roots;
use crate::model::{Detail, DiagnosticReason, HookOff, Item, Kind, KindId, Source};
use crate::reading::Builder;
use crate::reading::hook_handlers::{HOOKS, Origin, Repeats, handlers};
use crate::reading::setups;
pub(crate) use conditional::{ProjectTrust, append as append_conditional};
use in_plugin::plugin_handlers;
use switches::Switches;

/// Lists hooks on the tool page, starting with managed settings, then personal settings and enabled
/// plugins in `registry`. Creates one row per handler and uses the settings to flag hooks that
/// won't run. The setup directory is `home` and its settings files are in `files`. Files that can't
/// be read as JSON go in `unread`.
pub(crate) fn kind(
    roots: &Roots,
    home: &Path,
    files: &Files,
    effective: &Effective,
    registry: &Registry,
    b: &mut Builder,
) -> Kind {
    let mut unread = Vec::new();
    // List managed settings first, then personal settings, each with its source.
    let settings = files
        .managed
        .iter()
        .map(|id| (id, Source::Managed))
        .chain(files.user.iter().map(|id| (id, Source::User)));
    let mut items = from_settings(roots, settings, effective, &mut unread, b);
    for (plugin, root) in registry.on() {
        items.extend(plugin_handlers(roots, home, plugin, root, &mut unread, b));
    }
    let switches = Switches::read(effective);
    let selected = plugin_names::Selection::setup(effective, registry, b);
    for item in &mut items {
        switches.mark(item, registry, b);
        selected.mark(item);
    }
    // The same file can appear several times.
    unread.sort();
    unread.dedup();
    Kind {
        id: KindId::Hooks,
        files: Vec::new(),
        items,
        unread,
    }
}

/// Lists hooks on the project page from the project's shared and local settings files in `own` and
/// plugins enabled only in this project (`here`). Uses the combined effective settings to flag
/// hooks that won't run. The setup's plugin registry is `registry` and its directory is `home`.
pub(crate) fn in_project(
    roots: &Roots,
    effective: &Effective,
    own: &ProjectFiles,
    registry: &Registry,
    here: &Registry,
    home: &Path,
    b: &mut Builder,
) -> Kind {
    let mut unread = Vec::new();
    // List shared settings first, then local settings, each with its source.
    let sources = own
        .project
        .iter()
        .map(|id| (id, Source::Project))
        .chain(own.local.iter().map(|id| (id, Source::Local)));
    let mut items = from_settings(roots, sources, effective, &mut unread, b);
    for (plugin, root) in here.on() {
        items.extend(plugin_handlers(roots, home, plugin, root, &mut unread, b));
    }
    let switches = Switches::read(effective);
    let selected = plugin_names::Selection::project(effective, registry, here, b);
    for item in &mut items {
        switches.mark(item, registry, b);
        selected.mark(item);
    }
    Kind {
        id: KindId::Hooks,
        files: Vec::new(),
        items,
        unread,
    }
}

/// Lists hooks from multiple settings files, one row per handler. Reads the file IDs and sources in
/// `settings` in the order given. Adds malformed files to `unread` so the interface can explain
/// that it can't list their hooks. Both the tool and project pages use this list.
fn from_settings<'a>(
    roots: &Roots,
    settings: impl Iterator<Item = (&'a String, Source)>,
    effective: &Effective,
    unread: &mut Vec<String>,
    b: &mut Builder,
) -> Vec<Item> {
    let mut items = Vec::new();
    for (id, source) in settings {
        unread.extend(b.is_broken(id).then(|| id.clone()));
        // Skip the file if it won't open, contains invalid JSON, or defines no hooks.
        let Some(opened) = b.open(id) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        let Some(events) = read.node.get(HOOKS) else {
            continue;
        };
        let origin = Origin {
            kind: KindId::Hooks,
            event: |_| crate::reading::hook_handlers::Event::Required,
            fields,
            source,
            plugin: None,
            description: None,
            variables: super::command_variables(b, None),
            exec: super::PATHS,
        };
        // Events appear under the top-level `hooks` key.
        let at = [Step::Name(HOOKS.to_owned())];
        // Give identical handlers in the same file distinct IDs.
        let mut repeats = Repeats::new();
        let mut found = handlers(roots, &read, events, &at, &origin, &mut repeats, b);
        if source == Source::Managed && !effective.contributes(id, &[HOOKS]) {
            for item in &mut found {
                if let Detail::Hook(hook) = &mut item.detail
                    && hook.off.is_none()
                {
                    hook.off = Some(HookOff::ManagedSource);
                }
            }
        }
        items.extend(found);
    }
    items
}

/// Returns copies with their original IDs for setup hooks whose run status changes in the project.
/// The project's combined effective settings are in `effective`. The `registry` identifies plugins
/// the administrator requires to be enabled.
pub(crate) fn restated_in_project(
    setup: &Kind,
    effective: &Effective,
    registry: &Registry,
    here: &Registry,
    changed_components: &[Item],
    agents: &Kind,
    b: &mut Builder,
) -> Vec<Item> {
    let switches = Switches::read(effective);
    let selected = plugin_names::Selection::project(effective, registry, here, b);
    setups::restated(&setup.items, |item| {
        if let Detail::Hook(hook) = &item.detail
            && let Some(context) = &hook.context
        {
            let before = hook.off;
            let inactive = changed_components
                .iter()
                .chain(&agents.items)
                .find(|component| component.id == context.item)
                .map_or(
                    before == Some(HookOff::ComponentInactive),
                    conditional::inactive,
                );
            if matches!(
                before,
                Some(HookOff::InvalidType | HookOff::PluginAgentHooks)
            ) {
                return false;
            }
            switches.mark(item, registry, b);
            if let Detail::Hook(hook) = &mut item.detail {
                if inactive {
                    hook.off = Some(HookOff::ComponentInactive);
                }
                return before != hook.off;
            }
            return false;
        }
        let changed = switches.mark(item, registry, b);
        selected.mark(item) || changed
    })
}

/// Claude Code checks the command, URL, prompt, or tool name according to the handler type.
fn fields(ty: &str) -> Result<&'static [&'static str], DiagnosticReason> {
    match ty {
        "command" => Ok(&["command"]),
        "mcp_tool" => Ok(&["server", "tool"]),
        "http" => Ok(&["url"]),
        "prompt" | "agent" => Ok(&["prompt"]),
        _ => Err(DiagnosticReason::UnknownType),
    }
}
