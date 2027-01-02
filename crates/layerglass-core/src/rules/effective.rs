//! Builds the full set of kinds for the project page. Readers store the states they compute for the
//! project in `Project.restated`, which is combined here with the project's own items. Each tool's
//! reader determines which MCP servers take effect. This module resolves Claude Code subagent and
//! workflow name conflicts.

use std::collections::HashMap;

use super::shared::loaded_files;
use crate::model::declaration::{Scope, State};
use crate::model::{
    AgentSkip, Detail, Item, Kind, KindId, PluginState, PluginSwitch, Project, Setup, SetupFile,
    Source,
};

/// Precedence for loading subagents with the same name, highest first. See "Choose the subagent
/// scope" in the official documentation at <https://code.claude.com/docs/en/sub-agents>.
const SUBAGENT_ORDER: [Source; 4] = [
    Source::Managed,
    Source::Project,
    Source::User,
    Source::Plugin,
];

/// Tools that interpret configuration file by file rediscover all sources for the current
/// directory. Only entries in `Project.inherited` belong in the list, since entries on the personal
/// page that this project can't read must stay out. Even an empty project needs to detect
/// declarations on the personal page.
fn uses_declarations(setup: &Setup, project: &Project) -> bool {
    project
        .restated
        .iter()
        .chain(
            project
                .kinds
                .iter()
                .chain(&setup.kinds)
                .flat_map(|k| &k.items),
        )
        .next()
        .is_some_and(|item| matches!(&item.detail, Detail::Declaration(_)))
}

/// Project and inherited groups already follow the tool's own ordering. Personal defaults come
/// first and managed settings override them last. The five tools' adapters already resolve agent
/// and workflow name conflicts, so Claude Code precedence mustn't be applied again.
fn declaration_groups(setup: &Setup, project: &Project) -> Vec<Kind> {
    // When both sides have the same ID, use the later entry, which is the one read for this
    // project.
    let items: HashMap<&str, &Item> = setup
        .kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .chain(&project.restated)
        .map(|item| (item.id.as_str(), item))
        .collect();
    let inherited: Vec<&Item> = project
        .inherited
        .iter()
        .filter_map(|id| items.get(id.as_str()).copied())
        .collect();
    let mut groups = project.kinds.clone();
    for group in &mut groups {
        let mut before = Vec::new();
        let mut after = Vec::new();
        for &item in &inherited {
            let Detail::Declaration(fact) = &item.detail else {
                continue;
            };
            if fact.category.group() != group.id {
                continue;
            }
            if matches!(fact.scope, Scope::System | Scope::Managed) {
                after.push(item.clone());
            } else {
                before.push(item.clone());
            }
        }
        before.append(&mut group.items);
        before.extend(after);
        group.items = before;
    }
    groups
}

/// Returns the kinds recomputed for the current project. Native declarations keep the tool's order.
/// For Claude Code and Codex, project-specific items precede personal items.
pub fn effective_kinds(setup: &Setup, project: &Project) -> Vec<Kind> {
    if uses_declarations(setup, project) {
        return declaration_groups(setup, project);
    }
    let switches: HashMap<&str, &PluginSwitch> = project
        .plugin_switches
        .iter()
        .map(|switch| (switch.plugin.as_str(), switch))
        .collect();
    let restated: HashMap<&str, &Item> = project
        .restated
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    // Exclude everything supplied by a plugin disabled in this project.
    let off_here = |item: &Item| {
        item.plugin
            .as_deref()
            .and_then(|plugin| switches.get(plugin))
            .is_some_and(|switch| !switch.on)
    };
    setup
        .kinds
        .iter()
        .map(|kind| {
            let own = project.kinds.iter().find(|k| k.id == kind.id);
            let own_items: &[Item] = own.map_or(&[], |k| &k.items);
            // Selecting new entry points for instructions can change parents, depth, order, and the
            // set of imports. Use the project's result for the entire inherited group.
            let instructions: Vec<_> = if kind.id == KindId::ClaudeMd {
                project
                    .restated
                    .iter()
                    .filter(|i| matches!(i.detail, Detail::Memory(_)))
                    .collect()
            } else {
                Vec::new()
            };
            let everywhere = kind
                .items
                .iter()
                .filter(|_| instructions.is_empty())
                .chain(instructions.iter().copied())
                // Prefer the project's own copy of the same item, such as a plugin enabled only
                // here.
                .filter(|item| !own_items.iter().any(|mine| mine.id == item.id))
                .filter(|item| !off_here(item))
                .map(|item| match switches.get(item.id.as_str()) {
                    Some(switch) => switched(item, switch),
                    None => restated
                        .get(item.id.as_str())
                        .map_or_else(|| item.clone(), |here| (*here).clone()),
                });
            let items: Vec<Item> = own_items.iter().cloned().chain(everywhere).collect();
            // When a project disables a plugin, remove its file cards along with its items. Keep a
            // file if other items still use it. Also keep ordinary settings files with no items so
            // users can inspect empty files or parse errors.
            let files = own
                .map_or_else(Vec::new, |k| k.files.clone())
                .into_iter()
                .chain(
                    kind.files
                        .iter()
                        .filter(|file| {
                            !kind
                                .items
                                .iter()
                                .any(|item| &item.file == *file && off_here(item))
                                || items.iter().any(|item| &item.file == *file)
                        })
                        .cloned(),
                )
                .collect();
            let mut unread: Vec<String> = own.map_or_else(Vec::new, |k| k.unread.clone());
            for id in &kind.unread {
                if !unread.contains(id) {
                    unread.push(id.clone());
                }
            }
            Kind {
                id: kind.id,
                files,
                items: settle_names(kind.id, items),
                unread,
            }
        })
        .collect()
}

/// Applies the project's plugin state and prepends its switches. Leaves non-plugins and plugins
/// marked `Restricted`, `Untrusted`, or `ContextUnknown` unchanged.
fn switched(item: &Item, switch: &PluginSwitch) -> Item {
    let mut here = item.clone();
    if let Detail::Plugin(plugin) = &mut here.detail {
        if matches!(
            plugin.state,
            PluginState::Restricted | PluginState::Untrusted | PluginState::ContextUnknown
        ) {
            return here;
        }
        plugin.state = if switch.on {
            PluginState::On
        } else {
            PluginState::Off
        };
        let mut uses = switch.uses.clone();
        uses.append(&mut plugin.switches);
        plugin.switches = uses;
    }
    here
}

/// Resolves duplicate names according to the official documentation. Marks lower-priority subagents
/// as overridden. For dynamic workflows, project workflows override personal workflows with the
/// same name, so the personal ones are omitted. Plugin workflows run under a plugin-qualified name
/// and stay listed. See <https://code.claude.com/docs/en/workflows>. Returns other kinds unchanged.
fn settle_names(kind: KindId, items: Vec<Item>) -> Vec<Item> {
    match kind {
        KindId::Subagents => settle_subagents(items),
        KindId::Workflows => {
            let own: Vec<String> = items
                .iter()
                .filter(|item| item.source == Source::Project)
                .map(|item| item.name.clone())
                .collect();
            // Plugin workflow invocations include the plugin name (`/<plugin>:<name>`), so they
            // can't conflict with project workflows. Remove only personal workflows.
            items
                .into_iter()
                .filter(|item| {
                    item.source == Source::Project
                        || item.plugin.is_some()
                        || !own.contains(&item.name)
                })
                .collect()
        }
        _ => items,
    }
}

/// Keeps the original records for Claude Code subagents with the same name and marks definitions
/// replaced by higher-priority sources. The Hooks page uses the same result.
pub(crate) fn settle_subagents(items: Vec<Item>) -> Vec<Item> {
    mark_lower(items, &SUBAGENT_ORDER, |item| {
        if let Detail::Subagent(agent) = &mut item.detail {
            agent.skip = Some(AgentSkip::Overridden);
        }
    })
}

/// Identifies items with their own reason for not loading, such as an inactive Codex MCP server or
/// a subagent Claude Code skips. Preserves that reason because it tells the user more than
/// "Overridden".
fn is_off(item: &Item) -> bool {
    match &item.detail {
        Detail::McpServer(server) => server.off.is_some(),
        Detail::Subagent(agent) => agent.skip.is_some(),
        _ => false,
    }
}

/// Uses `mark` to flag lower-priority items with the same name as overridden. Only sources in
/// `order` participate. Skipped items neither override others nor lose their original skip reason.
fn mark_lower(items: Vec<Item>, order: &[Source], mark: fn(&mut Item)) -> Vec<Item> {
    let rank = |item: &Item| order.iter().position(|source| *source == item.source);
    // Evaluate every item before making changes so earlier edits can't influence later decisions.
    let beaten: Vec<bool> = items
        .iter()
        .map(|item| {
            let Some(mine) = rank(item) else {
                return false;
            };
            !is_off(item)
                && items.iter().any(|other| {
                    other.name == item.name
                        && rank(other).is_some_and(|theirs| theirs < mine)
                        && !is_off(other)
                })
        })
        .collect();
    items
        .into_iter()
        .zip(beaten)
        .map(|(mut item, beaten)| {
            if beaten {
                mark(&mut item);
            }
            item
        })
        .collect()
}

/// Lists each file once. For tools using declarations, `declaration_files` follows the rediscovered
/// sources. Otherwise project files precede setup files. A file read by both counts as active if
/// either side uses it and gets the combined set of kinds.
/// Instruction files use the project's recalculated reasons for inactivity so the tool page's
/// original state can't undo project exclusions. Files loaded on the tool page but no longer loaded
/// by any effective item or reference in the project remain visible and are marked inactive. If
/// both sides mention a file only through links, it still appears as a link.
pub fn effective_files(setup: &Setup, project: &Project) -> Vec<SetupFile> {
    files_for_kinds(setup, project, &effective_kinds(setup, project))
}

/// Lists only files rediscovered for this project. Each file's first kind comes from the registered
/// entry point. The remaining kinds and active state come from the current declarations so old
/// diagnostics or references on the personal page can't affect the project page. Files with no
/// items come last.
fn declaration_files(setup: &Setup, project: &Project, kinds: &[Kind]) -> Vec<SetupFile> {
    let sources: HashMap<_, _> = setup
        .files
        .iter()
        .chain(&project.files)
        .map(|file| (file.file.as_str(), file))
        .collect();
    let mut indices = HashMap::new();
    let mut files = Vec::new();
    let mut include = |id: &str, kind: KindId, idle: bool| {
        let Some(&source) = sources.get(id) else {
            return;
        };
        let index = *indices.entry(source.file.as_str()).or_insert_with(|| {
            let mut file = source.clone();
            file.kinds.truncate(1);
            file.idle = true;
            files.push(file);
            files.len() - 1
        });
        let file = &mut files[index];
        if !file.kinds.contains(&kind) {
            file.kinds.push(kind);
        }
        file.idle &= idle;
    };
    let mut references = Vec::new();
    for kind in kinds {
        for item in &kind.items {
            let Detail::Declaration(fact) = &item.detail else {
                continue;
            };
            include(
                &item.file,
                kind.id,
                matches!(fact.state, State::Disabled | State::Overridden),
            );
            for id in fact.uses.iter().filter_map(|u| u.file.as_deref()) {
                references.push((
                    id,
                    kind.id,
                    !matches!(fact.state, State::Selected | State::Unconfirmed),
                ));
            }
        }
    }
    for (id, kind, idle) in references {
        include(id, kind, idle);
    }
    for id in &project.without_items {
        if let Some(kind) = sources.get(id.as_str()).and_then(|file| file.kinds.first()) {
            include(id, *kind, false);
        }
    }
    files
}

/// Assembles project files using the effective kinds already computed for this query.
pub(crate) fn files_for_kinds(setup: &Setup, project: &Project, kinds: &[Kind]) -> Vec<SetupFile> {
    if uses_declarations(setup, project) {
        return declaration_files(setup, project, kinds);
    }
    let mut out: Vec<SetupFile> = Vec::new();
    let mut positions: HashMap<&str, usize> = HashMap::new();
    for file in project.files.iter().chain(&setup.files) {
        match positions.get(file.file.as_str()) {
            Some(&index) => {
                let seen = &mut out[index];
                for kind in &file.kinds {
                    if !seen.kinds.contains(kind) {
                        seen.kinds.push(*kind);
                    }
                }
                seen.idle &= file.idle;
                seen.linked &= file.linked;
            }
            None => {
                positions.insert(&file.file, out.len());
                out.push(file.clone());
            }
        }
    }
    let loaded = loaded_files(kinds, project.settings.as_ref(), false);
    let mut candidates = loaded_files(&setup.kinds, None, false);
    // Both the project root and subdirectories can declare files. Exclude overridden parent
    // references even if the personal configuration has no key with the same name.
    candidates.extend(loaded_files(&project.kinds, None, false));
    let mut memories = HashMap::new();
    for kind in kinds {
        for item in &kind.items {
            if let Detail::Memory(memory) = &item.detail {
                let active = memories.entry(item.file.as_str()).or_insert(false);
                *active |= memory.off.is_none();
            }
        }
    }
    for file in &mut out {
        if candidates.contains(file.file.as_str()) && !loaded.contains(file.file.as_str()) {
            file.idle = true;
        }
        if file
            .kinds
            .iter()
            .all(|kind| matches!(kind, KindId::ClaudeMd | KindId::CodexInstructions))
            && let Some(active) = memories.get(file.file.as_str())
        {
            // Even after the instruction budget runs out, another effective configuration key may
            // still read the same file.
            file.idle = !active && !loaded.contains(file.file.as_str());
        }
    }
    out
}
