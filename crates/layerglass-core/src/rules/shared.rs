//! Checks whether two tools read the same file on disk. For example, a skill can have links in
//! `~/.claude/skills` and `~/.agents/skills` pointing to the same directory. Or Codex may read a
//! project's `AGENTS.md` directly while Claude Code imports it through `@AGENTS.md` in `CLAUDE.md`.
//! These results supply "Also configured for" in the detail pane and the other tool's small badge
//! in the list.
//!
//! Only paths that resolve to the same location after following all symbolic links count
//! (`FileMeta.real`). Counting separate copies with identical content or files with similar
//! functions would require guesswork. A file counts as read only if the tool loads it. A Markdown
//! link in an instruction file merely points to a file the tool reads on demand, so it doesn't
//! count. Tools with configuration or project records can participate even without an installation.

use std::collections::{HashMap, HashSet};

use super::{
    diagnostics::EffectiveReferences,
    scope::{Scope, scopes},
};
use crate::model::{
    Detail, Item, Kind, KindId, PluginState, ProjectSettings, Report, SetupFile, SharedWith,
    ShownSetup, ToolId, UseHow, UseState,
};

/// What one tool reads on the current page.
struct Side<'r> {
    tool: ToolId,
    /// IDs of files read on this page that qualify for sharing.
    files: Vec<&'r str>,
    /// Maps each file ID to the ID and kind of every item representing that file. One file can
    /// represent several items, for example when two instruction files each import it. Items
    /// written inside larger files don't count because sharing applies to whole files rather than
    /// individual lines.
    items: HashMap<&'r str, Vec<(&'r str, KindId)>>,
}

/// Lists each tool's files on this page that another tool also reads. `shown` identifies the
/// displayed setup for each tool. On a project page, `project` is the project ID. Only reads for
/// that project count, and tools that haven't registered it are excluded. On a tool page, `project`
/// is `None`. Results sort by tool, target, and other tool so the order stays the same across
/// reads.
pub fn shared_with(
    report: &Report,
    shown: &[ShownSetup],
    project: Option<&str>,
) -> Vec<SharedWith> {
    in_scope(
        report,
        &scopes(report, shown, project),
        &super::diagnostics::file_index(report),
    )
}

/// Records shared use only when there's evidence that both tools read the file in the current
/// scope.
pub(super) fn in_scope(
    report: &Report,
    views: &[Scope<'_>],
    real: &HashMap<&str, &crate::model::FileMeta>,
) -> Vec<SharedWith> {
    let sides: Vec<Side> = views
        .iter()
        .filter(|view| {
            report
                .tools
                .iter()
                .any(|tool| tool.id == view.tool && tool.has_project_context())
        })
        .map(|view| {
            let here = view.project;
            let kinds = view.kinds.as_ref();
            let files = view.files.as_ref();
            let mut items: HashMap<&str, Vec<(&str, KindId)>> = HashMap::new();
            for kind in kinds {
                for item in kind.items.iter().filter(|item| loads(item)) {
                    if item.represents_file() {
                        items
                            .entry(item.file.as_str())
                            .or_default()
                            .push((item.id.as_str(), kind.id));
                    }
                }
            }
            let loaded = loaded_files(
                kinds,
                here.and_then(|project| project.settings.as_ref()),
                true,
            );
            Side {
                tool: view.tool,
                files: listed(files, real)
                    .into_iter()
                    .filter(|file| loaded.contains(*file))
                    .collect(),
                items,
            }
        })
        .collect();
    // Map each physical file to every tool that reads it and the file ID that tool uses.
    let mut readers: HashMap<&str, Vec<(usize, &str)>> = HashMap::new();
    for (index, side) in sides.iter().enumerate() {
        for file in &side.files {
            if let Some(target) = real.get(file) {
                readers
                    .entry(target.real.as_str())
                    .or_default()
                    .push((index, file));
            }
        }
    }
    let mut out = Vec::new();
    // Borrow IDs from the current report for the index and deduplication table. Only relationships
    // passed to the window need their own copies.
    let mut seen = HashSet::new();
    for places in readers.values() {
        for &(mine, my_file) in places {
            for &(theirs, their_file) in places {
                let (me, other) = (&sides[mine], &sides[theirs]);
                if me.tool == other.tool {
                    continue;
                }
                // Add one record for the file and another for each item representing it so the
                // detail pane can look it up by either ID.
                let mine_items = me.items.get(my_file).map(Vec::as_slice).unwrap_or_default();
                let targets = std::iter::once(my_file).chain(mine_items.iter().map(|(id, _)| *id));
                // If the other tool has several items, open the first when the user follows the
                // link.
                let theirs_item = other.items.get(their_file).and_then(|list| list.first());
                for target in targets {
                    let key = (order(me.tool), target, order(other.tool), their_file);
                    if seen.insert(key) {
                        out.push(SharedWith {
                            tool: me.tool,
                            target: target.to_owned(),
                            by: other.tool,
                            file: their_file.to_owned(),
                            item: theirs_item.map(|(id, _)| (*id).to_owned()),
                            kind: theirs_item.map(|(_, kind)| *kind),
                        });
                    }
                }
            }
        }
    }
    // `HashMap` order varies between runs. Sort the results for a stable order.
    out.sort_by(|a, b| {
        (order(a.tool), &a.target, order(a.by), &a.file).cmp(&(
            order(b.tool),
            &b.target,
            order(b.by),
            &b.file,
        ))
    });
    out
}

/// Indexes items representing whole files by tool and file ID. When several items represent one
/// file, keeps the first one that loads or the first item if none load.
pub(super) fn file_items<'a>(
    views: &'a [Scope<'_>],
) -> HashMap<(u32, &'a str), (&'a Item, KindId)> {
    let mut found: HashMap<_, (&Item, KindId)> = HashMap::new();
    for view in views {
        for kind in view.kinds.as_ref() {
            for item in kind.items.iter().filter(|item| item.represents_file()) {
                let slot = found
                    .entry((view.tool.code, item.file.as_str()))
                    .or_insert((item, kind.id));
                if loads(item) && !loads(slot.0) {
                    *slot = (item, kind.id);
                }
            }
        }
    }
    found
}

/// Checks whether an active item loads its content. Disabled components stay in the report, but
/// sharing badges depend on whether they can currently load.
fn loads(item: &Item) -> bool {
    match &item.detail {
        Detail::Declaration(fact) => fact.state == crate::model::declaration::State::Selected,
        Detail::Memory(memory) => memory.off.is_none(),
        Detail::Skill(skill) => skill.loads(),
        Detail::McpServer(server) => server.off.is_none() && server.diagnostic.is_none(),
        Detail::Subagent(agent) => agent.skip.is_none(),
        Detail::Hook(hook) => hook.off.is_none() && hook.context.is_none(),
        Detail::Plugin(plugin) => plugin.state == PluginState::On,
        Detail::Setting(setting) => {
            setting.trust == crate::model::SettingTrust::Satisfied && setting.only_in.is_empty()
        }
        Detail::ConfigKey(key) => key.ignored.is_none(),
        _ => true,
    }
}

/// Identifies files actually loaded on the current page. Configuration files containing items,
/// active items, and resolved references that load files all count. Arguments, ordinary links, and
/// inactive targets remain available for inspection. Sharing requires a confirmed source. The file
/// list marks a reference as inactive only when that status is certain. It keeps candidates when
/// override information is incomplete.
pub(super) fn loaded_files<'a>(
    kinds: &'a [Kind],
    settings: Option<&ProjectSettings>,
    require_confirmed: bool,
) -> HashSet<&'a str> {
    let effective = settings.map(EffectiveReferences::new);
    let active: HashSet<&str> = kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .filter(|item| loads(item))
        .map(|item| item.id.as_str())
        .collect();
    let mut files: HashSet<&str> = kinds
        .iter()
        .flat_map(|kind| &kind.files)
        .map(String::as_str)
        .collect();
    for item in kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .filter(|item| active.contains(item.id.as_str()))
    {
        files.insert(item.file.as_str());
        for used in item.uses() {
            // Container settings remain traceable. Executable files count as shared only through
            // the command that takes effect. Use the same leaf sources as Health to determine
            // overrides and unknown states.
            let merged = match item.detail {
                Detail::ConfigKey(_) => {
                    matches!(used.how, UseHow::Select | UseHow::Run | UseHow::Credential)
                }
                Detail::Setting(_) => matches!(used.how, UseHow::Run | UseHow::Credential),
                _ => false,
            };
            if merged
                && effective.as_ref().is_some_and(|keys| {
                    !keys
                        .applies(item, used.written.as_ref())
                        .unwrap_or(!require_confirmed)
                })
            {
                continue;
            }
            if used.state == UseState::Found
                && !matches!(
                    used.how,
                    UseHow::Link | UseHow::Argument | UseHow::Switch | UseHow::Memory
                )
                && used.item.as_deref().is_none_or(|id| active.contains(id))
                && let Some(file) = &used.file
            {
                files.insert(file.as_str());
            }
        }
    }
    files
}

/// Returns the IDs of files that count as read on this page. Excludes files that are present on
/// disk but ineligible, such as skills synced from another account, and files missing from `real`.
fn listed<'r>(
    files: &[SetupFile],
    real: &HashMap<&'r str, &crate::model::FileMeta>,
) -> Vec<&'r str> {
    files
        .iter()
        .filter(|file| !file.idle)
        .filter_map(|file| real.get_key_value(file.file.as_str()).map(|(id, _)| *id))
        .collect()
}

/// Sorts shared sources by registered ID for a stable order.
fn order(tool: ToolId) -> u32 {
    tool.code
}
