//! Converts a tool's registered sources and decisions about what takes effect into setups, kinds
//! and items for the report. Evaluates each project separately so project overrides stay off the
//! user's setup page.
use super::registration::{in_project, inventory, register_sources};
use super::relations::Declared;
use super::{FileRules, content, merged};
use crate::model::declaration::{Category, Content, Scope, State};
use crate::{
    PreviewDirectory,
    model::ids,
    model::{
        Declaration, Detail, Group, Item, Kind, KindId, Lines, Project, Setup, SetupFile, Source,
        Tool, ToolHeading, ToolId, ToolStatus,
    },
    model::{ToolClient, ToolInstallation},
    reading::{Builder, Defined},
    sources::{At, Inventory, SourceFile, project_name},
    tools::ToolInfo,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The same client and configuration directory share file IDs across the user's setup page and the
/// project page.
fn scope(setup: &str, installed: Option<&ToolClient>) -> String {
    format!(
        "{}:{}",
        setup,
        installed.map_or("", |client| client.id.as_str())
    )
}

/// The report distinguishes configuration directories from actual installations. A shared file
/// alone doesn't justify adding another tool.
pub(super) fn tool(
    rules: &dyn FileRules,
    b: &mut Builder,
    heading: ToolHeading,
    folders: Vec<crate::tools::ProjectSetup>,
    preview: Option<&PreviewDirectory>,
    record: &mut ToolInstallation,
) -> Tool {
    let id = heading.id;
    let roots = b.roots();
    let item = rules.info();
    let mut status = heading.status;
    if !status.available() && record.project_configuration {
        status = ToolStatus::ProjectOnly;
    }
    let mut setups = Vec::new();
    if status.available() || status == ToolStatus::ProjectOnly {
        for crate::tools::ProjectSetup {
            folder: found,
            records,
            projects,
        } in folders
        {
            let Some(base) = inventory(rules, b, None, &found.home, record.clients.first(), None)
            else {
                continue;
            };
            record.restricted |= base.incomplete;
            let setup_id = ids::id('s', &[item.key, &found.home.to_string_lossy()]);
            b.setup_homes.insert(setup_id.clone(), found.home.clone());
            let local = if status == ToolStatus::ProjectOnly {
                Contents::default()
            } else {
                let scope = scope(&setup_id, record.clients.first());
                let mut contents = project_files(b, base, rules, &scope, &found.home, None);
                list_kinds(&mut contents.kinds, item, false);
                contents
            };
            let mut setup = Setup {
                id: setup_id,
                how: found.how,
                home: roots.display(&found.home),
                global: roots.display(&found.home),
                provider: None,
                provider_issue: None,
                login: None,
                kinds: local.kinds,
                files: local.files,
                projects: Vec::new(),
            };
            for (path, real) in &projects {
                add_project(
                    rules,
                    b,
                    &mut setup,
                    record,
                    (path, real, records.get(path)),
                    None,
                    status,
                );
            }
            if let Some(grant) = preview {
                let (_, real) = grant.places();
                add_project(
                    rules,
                    b,
                    &mut setup,
                    record,
                    (real, real, records.get(real)),
                    Some(grant),
                    status,
                );
            }
            setups.push(setup);
        }
    }
    Tool {
        id,
        status,
        version: heading.version,
        setups,
    }
}

/// Reads from the resolved directory and displays the recorded path. Stores only IDs for user items
/// unless the project reads them differently, in which case it saves a separate copy.
fn add_project(
    rules: &dyn FileRules,
    b: &mut Builder,
    setup: &mut Setup,
    record: &mut ToolInstallation,
    (path, real, history): (&Path, &Path, Option<&crate::tools::ProjectRecord>),
    preview: Option<&PreviewDirectory>,
    status: ToolStatus,
) {
    let Some(home) = b.setup_homes.get(&setup.id).cloned() else {
        return;
    };
    let roots = b.roots();
    let installed = record.clients.first();
    let Some(catalog) = inventory(rules, b, Some((real, history)), &home, installed, preview)
    else {
        return;
    };
    record.restricted |= catalog.incomplete;
    let mut scope = scope(&setup.id, installed);
    // Temporary authorizations start at 1. Known projects and user sources use 0, so opening a file
    // checks only its identity.
    let generation = preview.map_or(0, PreviewDirectory::generation);
    if status == ToolStatus::ProjectOnly {
        // Tools found only in a project expose no user files. Even shared sources expire with the
        // authorization.
        scope.push_str(&format!(":{generation}"));
    }
    let mut combined = project_files(b, catalog, rules, &scope, &home, Some((real, generation)));
    list_kinds(&mut combined.kinds, rules.info(), true);
    let personal: HashMap<&str, &Item> = setup
        .kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .map(|item| (item.id.as_str(), item))
        .collect();
    let without_items = unlisted(&combined);
    let mut inherited = Vec::new();
    let mut restated = Vec::new();
    for kind in &mut combined.kinds {
        if status == ToolStatus::ProjectOnly {
            break;
        }
        // Explicitly appended user instructions can follow project instructions. Keep the entire
        // group together only if splitting it would change the order.
        if kind.id == KindId::CodexInstructions
            && !kind.items.is_sorted_by_key(|item| match &item.detail {
                Detail::Declaration(d) if matches!(d.scope, Scope::System | Scope::Managed) => 2,
                _ if item.source == Source::Project => 1,
                _ => 0,
            })
        {
            continue;
        }
        let (own, others) = std::mem::take(&mut kind.items)
            .into_iter()
            .partition(|item| item.source == Source::Project);
        kind.items = own;
        for item in others {
            inherited.push(item.id.clone());
            if personal.get(item.id.as_str()) != Some(&&item) {
                restated.push(item);
            }
        }
    }
    combined
        .files
        .retain(|file| !setup.files.iter().any(|f| f.file == file.file));
    setup.projects.push(Project {
        preview: preview.is_some(),
        id: ids::project_id(path),
        name: project_name(path),
        path: roots.display(path),
        gone: false,
        trust: history.and_then(|r| r.trust),
        used: history.is_some_and(|r| r.used),
        last_used: history.and_then(|r| r.last_used),
        kinds: combined.kinds,
        files: combined.files,
        plugin_switches: vec![],
        inherited,
        without_items,
        restated,
        settings: combined.settings,
    });
}

/// Combined registration results. Kinds contain only items. The file table retains empty files and
/// declarations that have no effect.
#[derive(Default)]
struct Contents {
    kinds: Vec<Kind>,
    files: Vec<SetupFile>,
    settings: Option<crate::model::ProjectSettings>,
}

/// IDs of files that were read but contain no items and aren't referenced by any item.
fn unlisted(contents: &Contents) -> Vec<String> {
    let mut listed: HashSet<&str> = HashSet::new();
    for item in contents.kinds.iter().flat_map(|kind| &kind.items) {
        listed.insert(&item.file);
        if let Detail::Declaration(fact) = &item.detail {
            listed.extend(fact.uses.iter().filter_map(|used| used.file.as_deref()));
        }
    }
    let files = contents.files.iter().map(|file| &file.file);
    files
        .filter(|id| !listed.contains(id.as_str()))
        .cloned()
        .collect()
}

/// An empty group created the first time a kind appears.
fn empty(id: KindId) -> Kind {
    Kind {
        id,
        files: vec![],
        items: vec![],
        unread: vec![],
    }
}

/// Adds supported kinds with no content and sorts them in the tool's registration order. On the
/// project page, adds only kinds that can be configured in a project. This keeps the sidebar order
/// independent of file read order.
fn list_kinds(kinds: &mut Vec<Kind>, info: &ToolInfo, in_project: bool) {
    // Kinds supplied only by plugins have no configuration location of their own but still appear
    // on the user's setup page.
    let order: Vec<_> = if let Some(texts) = info.texts {
        texts.kinds.rows.iter().map(|row| row.kind).collect()
    } else {
        info.places.iter().map(|p| p.kind).collect()
    };
    for &id in &order {
        if in_project
            && !info
                .places
                .iter()
                .any(|p| p.kind == id && p.project.is_some())
        {
            continue;
        }
        if !kinds.iter().any(|k| k.id == id) {
            kinds.push(empty(id));
        }
    }
    kinds.sort_by_key(|k| {
        order
            .iter()
            .position(|&id| id == k.id)
            .unwrap_or(order.len())
    });
}

/// The item's category determines its directory. Skills and hooks use the entry file's directory.
/// Plugins use the plugin root because the manifest can be several levels down. If the manifest is
/// missing, the item may be registered on another file in the plugin.
fn resource_dir<'a>(kind: Category, file: &'a SourceFile, path: &'a Path) -> Option<&'a Path> {
    match kind {
        Category::Skills if path.ends_with("SKILL.md") => path.parent(),
        Category::Hooks if path.ends_with("HOOK.md") => path.parent(),
        Category::Plugins | Category::Extensions => file.plugin_root.as_deref(),
        _ => None,
    }
}

/// Registers sources before resolving relationships to allow forward references. Invalid or
/// rejected entries have no readable content.
fn project_files(
    b: &mut Builder,
    mut catalog: Inventory,
    rules: &dyn FileRules,
    setup: &str,
    config: &Path,
    project: Option<(&Path, u64)>,
) -> Contents {
    let tool = ToolId {
        code: rules.info().code,
    };
    let server_keys = rules.server_keys();
    let mut result = Contents::default();
    let files = register_sources(
        b,
        &mut catalog,
        setup,
        project.map_or(0, |(_, generation)| generation),
    );
    // The adapter supplies the native instruction order independently of file registration order.
    let mut setting_order = Vec::new();
    let mut instruction_order = HashMap::new();
    let declared = Declared::new(&catalog);
    for (n, file) in catalog.files.iter().enumerate() {
        let id = &files[n];
        let commands = super::commands::Commands {
            rules,
            config,
            project: project.map(|(path, _)| path),
            source: file,
            entry: catalog.registry[n].as_ref(),
        };
        let opened = b.open(id);
        let read = opened.as_ref().and_then(|file| file.json());
        if file.kind == Category::Instructions
            && let Some(position) = file.position
        {
            instruction_order.insert(id.as_str(), position);
        }
        let mut kinds = vec![file.kind.group()];
        let mut inactive = !declared.facts[n].is_empty();
        for (position, fact) in declared.facts[n].iter().enumerate() {
            let kind = fact.kind.group();
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
            let k = match result.kinds.iter().position(|k| k.id == kind) {
                Some(i) => &mut result.kinds[i],
                None => {
                    result.kinds.push(empty(kind));
                    result.kinds.last_mut().unwrap()
                }
            };
            if file.problem.is_some() && !k.unread.contains(id) {
                k.unread.push(id.clone());
            }
            inactive &= matches!(fact.state, State::Disabled | State::Overridden);
            // When the item is the file itself, use the file's description, directory and links.
            // Keys in a configuration file use only their own descriptions.
            let whole = file.folder.is_some()
                && (fact.kind == file.kind || matches!(fact.at, At::File | At::Line(_)));
            let item = declared.item_id(n, position, &files);
            if let At::Path(path) | At::Field(path) = &fact.at
                && kind != KindId::Settings
            {
                b.define(id, Defined::entry(path.clone(), item.clone(), kind));
            }
            // Show the filename when the decision applies to the entire file.
            let name = if file.problem.is_some() || fact.key == fact.kind.key() {
                catalog.entry_name(n)
            } else {
                fact.key.clone()
            };
            let mut row = Declaration {
                tool,
                problem: file.problem,
                category: fact.kind,
                scope: file.scope,
                state: fact.state,
                reason: fact.reason,
                description: fact
                    .description
                    .clone()
                    .or_else(|| file.description.clone().filter(|_| whole)),
                folder: file.folder.clone().filter(|_| whole),
                link: file.target.clone().filter(|_| whole && file.linked),
                relations: declared.relations(n, position, &files),
                value: fact.value.clone(),
                invocation: if fact.state == State::Selected {
                    fact.invocation.as_deref().cloned()
                } else {
                    None
                },
                content: fact.hook.as_deref().cloned().map(Content::Hook),
                fields: Vec::new(),
                owner: fact.hook.as_ref().map(|_| crate::model::FieldOwner::Hook),
                contents: None,
                uses: Vec::new(),
            };
            if !matches!(fact.at, At::Path(_))
                && let Some(entry) = &catalog.registry[n]
                && let Some(dir) = resource_dir(fact.kind, file, &entry.path)
            {
                row.contents = crate::reading::folder_tree::deferred(dir, id, entry, b);
            }
            if file.problem.is_none()
                && let Some(read) = &read
            {
                content::fill(&mut row, &name, file.kind, fact, read, &server_keys);
                if kind == KindId::Settings {
                    for key in content::documented_keys(tool, file.kind, fact, read, &item) {
                        b.define(id, key);
                    }
                }
                row.uses = commands.uses(read, fact, &row, b);
            }
            if project.is_some() && kind == KindId::Settings {
                setting_order.push(merged::Position::new(file, n, &fact.at, read.as_ref()));
            }
            k.items.push(Item {
                id: item,
                group: Group::Plain,
                source: if in_project(file) {
                    Source::Project
                } else if file.scope == Scope::Managed {
                    Source::Managed
                } else {
                    Source::User
                },
                file: id.clone(),
                plugin: None,
                name,
                lines: match &fact.at {
                    At::File => None,
                    At::Line(n) => Some(Lines { from: *n, to: *n }),
                    At::Path(path) | At::Field(path) => {
                        read.as_ref().and_then(|r| r.lines_at(path))
                    }
                },
                detail: Detail::Declaration(row),
            });
        }
        result.files.push(SetupFile {
            file: id.clone(),
            kinds,
            idle: inactive,
            linked: false,
        });
    }
    if project.is_some() {
        result.settings = Some(merged::settings(&result.kinds, setting_order));
    }
    referenced_files(&mut result);
    if let Some(group) = result
        .kinds
        .iter_mut()
        .find(|k| k.id == KindId::CodexInstructions)
    {
        group.items.sort_by_key(|item| {
            instruction_order
                .get(item.file.as_str())
                .copied()
                .unwrap_or(u32::MAX)
        });
    }
    result
}

/// Keeps registered sources first and appends files referenced by commands in order of first
/// appearance.
fn referenced_files(result: &mut Contents) {
    let mut positions: HashMap<_, _> = result
        .files
        .iter()
        .enumerate()
        .map(|(n, f)| (f.file.clone(), n))
        .collect();
    for kind in &result.kinds {
        for item in &kind.items {
            let Detail::Declaration(d) = &item.detail else {
                continue;
            };
            let idle = !matches!(d.state, State::Selected | State::Unconfirmed);
            for file in d.uses.iter().filter_map(|u| u.file.as_ref()) {
                let position = positions.entry(file.clone()).or_insert_with(|| {
                    result.files.push(SetupFile {
                        file: file.clone(),
                        kinds: vec![],
                        idle: true,
                        linked: false,
                    });
                    result.files.len() - 1
                });
                let entry = &mut result.files[*position];
                entry.idle &= idle;
                if !entry.kinds.contains(&kind.id) {
                    entry.kinds.push(kind.id);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/tools/file_tool.rs"]
mod tests;
