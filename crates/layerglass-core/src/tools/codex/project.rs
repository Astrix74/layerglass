//! The Codex reader checks directories with a Codex entry in the inventory and projects recorded by
//! Codex itself. Those records include folders where someone has used Codex (working directories
//! from session records and projects added in the Codex app) and folders with trust records in
//! `[projects]` in `config.toml`. The `[projects]` table is only a trust list. The Codex app
//! creates and trusts folders during chats, so Codex has never run in many of the listed folders.
//! Layerglass checks documented locations without walking the project directory. Codex skips
//! configuration in untrusted project layers (see
//! <https://learn.chatgpt.com/docs/config-file/config-basic>). Layerglass marks those settings as
//! inactive but still looks for skills in `.codex/skills`.
//!
//! After reading all the kinds in a setup, `tools/codex/mod.rs` calls `all` and stores the result
//! in `Setup.projects`.

/// Configuration files for each project layer and the directories that actually supply hooks.
mod layers;
/// Existing items the project replaces and items unique to this project.
mod project_state;
/// Trust decisions for the current project and each configuration directory.
mod trust;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::config::{self, Effective};
use super::{app_projects, hooks, instructions, mcp, plugins, rules, sessions, skills, subagents};
use crate::fs::paths::{self, Roots};
use crate::model::ids::project_id;
use crate::model::{Kind, KindId, Project, SetupFile};
use crate::reading::Builder;
use crate::reading::all_files;
use crate::sources::project_name;
use crate::sources::repo;

/// Global settings and components the project reader needs.
pub(super) struct Shared<'a> {
    /// The setup directory, which contains session records and the Codex app's project list.
    pub home: &'a Path,
    pub version: Option<&'a str>,
    /// The effective configuration before entering the project. It determines trust, root markers
    /// and the values to use when the project supplies no new configuration.
    pub effective: &'a Effective<'a>,
    /// Plugins identified from the user's configuration. Projects without their own configuration
    /// inherit them unchanged.
    pub registry: &'a plugins::Registry,
    /// Maps file IDs to item IDs for items in the user's configuration. Plugin directories use this
    /// mapping to label each file.
    pub defined: &'a HashMap<String, String>,
    /// Files listed on the user's setup page. The project omits files it reads the same way.
    pub files: &'a [SetupFile],
    /// The setup's Hooks tab, used to identify hooks the project reads differently.
    pub hooks: &'a Kind,
    /// The setup's Skills tab, used to identify bundled skills the project reads differently.
    pub skills: &'a Kind,
    /// The setup's configuration file cards. The merged project configuration retains their
    /// original sources.
    pub config: &'a Kind,
    /// MCP items on the tool page, used to replace servers whose settings merge differently in the
    /// project.
    pub mcp: &'a Kind,
    /// Plugin states on the tool page, which project switches update.
    pub plugins: &'a Kind,
    pub subagents: &'a Kind,
}

/// Reads session and desktop state only once. The trust list comes from the merged configuration,
/// and the setup page reuses the contents.
pub(super) fn records(
    b: &mut Builder,
    folder: &crate::reading::setups::Found,
) -> crate::tools::Records {
    let home = &folder.home;
    let files = config::files(b.roots(), home, b);
    b.take_touched();
    let mut records: crate::tools::Records = trust::records(&files.evaluate(None, None))
        .into_iter()
        .map(|(dir, trust)| {
            (
                dir,
                crate::tools::ProjectRecord {
                    trust,
                    ..Default::default()
                },
            )
        })
        .collect();
    let mut used = sessions::folders(home);
    for dir in app_projects::folders(home) {
        used.entry(dir).or_insert(None);
    }
    for (dir, last_used) in used {
        let record = records.entry(dir).or_default();
        record.used = true;
        record.last_used = last_used;
    }
    records
}

/// Starts with trust records in configuration order, then adds session and app records, the preview
/// directory, and projects from the shared inventory.
pub(super) fn all(
    roots: &Roots,
    shared: &Shared,
    b: &mut Builder,
    records: &crate::tools::Records,
    projects: &std::collections::BTreeMap<PathBuf, PathBuf>,
) -> Vec<Project> {
    let recorded = trust::records(shared.effective);
    let levels = trust::index(&recorded);
    let preview = b.preview.clone();
    let mut seen = HashSet::new();
    let out = recorded
        .iter()
        .map(|(path, _)| path)
        .chain(records.keys())
        .chain(preview.iter())
        .chain(projects.keys())
        .filter(|dir| {
            dir.is_absolute() && !roots.home.starts_with(dir) && seen.insert(dir.as_path())
        })
        .map(|dir| {
            let usage = records.get(dir).filter(|r| r.used).map(|r| r.last_used);
            project(roots, dir, &levels, usage, shared, b)
        })
        .collect();
    // Project processing is complete. Don't associate subsequent commands with any project.
    b.project_dir = None;
    out
}

/// What a project adds to this setup. `dir` is the project directory and `levels` maps paths to
/// trust decisions. `usage` is present for a session directory or a project added in the app and
/// carries the latest known session modification time, if any. Skip configuration discovery for
/// missing directories. Read instructions according to the active project's trust and byte budget,
/// discover skills by directory, and check trust per source for configuration and extensions.
fn project(
    roots: &Roots,
    dir: &Path,
    levels: &trust::Levels,
    usage: Option<Option<u64>>,
    shared: &Shared,
    b: &mut Builder,
) -> Project {
    let gone = paths::real_dir(dir).is_none();
    let repository = repo::codex_checkout(roots, dir, |path| b.watch_named_file(path));
    let main = repository.as_ref().map(|repo| repo.main.as_path());
    let mut active = trust::active(levels, dir, main);
    let mut kinds: Vec<Kind> = Vec::new();
    let mut files_here = Vec::new();
    let mut restated = Vec::new();
    let mut settings = None;
    let mut plugin_switches = Vec::new();
    if !gone {
        b.project_dir = Some(dir.to_path_buf());
        let folders = config::folders(roots, dir, shared.effective, b);
        let root_level = folders
            .configuration
            .first()
            .and_then(|path| trust::decision(levels, path))
            .or_else(|| main.and_then(|path| trust::decision(levels, path)));
        for folder in &folders.guidance {
            b.watch_tree(folder.join(".agents/skills"));
            b.watch_names(
                folder.clone(),
                &[".agents", "AGENTS.md", "AGENTS.override.md"],
            );
            b.watch_names(folder.join(".agents"), &["skills"]);
        }
        let mut configs = Vec::new();
        for folder in &folders.configuration {
            b.watch_tree(folder.join(".codex/agents"));
            b.watch_tree(folder.join(".codex/rules"));
            b.watch_names(folder.clone(), &[".codex"]);
            let dot_codex = folder.join(".codex");
            // The user layer already includes the Codex setup directory. Skip the project layer
            // even when a symbolic link points there.
            if crate::same_folder(&dot_codex, shared.home) {
                continue;
            }
            b.watch_tree(dot_codex.join("skills"));
            b.reading(KindId::CodexConfig);
            let trusted = trust::decision(levels, folder).or(root_level) == Some(true);
            configs.push(layers::Layer::read(folder, trusted, repository.as_ref(), b));
        }
        let project_ids: Vec<_> = configs
            .iter()
            .filter(|layer| layer.trusted)
            .flat_map(layers::Layer::files)
            .map(|(_, id, keys)| (id.to_owned(), keys))
            .collect();
        // Records from before entering the project determine which configuration layers can load.
        // The active project and its instructions use the final merged `projects` table, which can
        // include records from loaded layers.
        let sets_project_records = project_ids.iter().any(|(id, keys)| {
            keys.includes("projects")
                && b.open(id).is_some_and(|opened| {
                    opened
                        .loaded
                        .node()
                        .and_then(|node| node.get("projects"))
                        .is_some()
                })
        });
        let context =
            (!project_ids.is_empty()).then(|| shared.effective.files.for_project(project_ids, b));
        let evaluated = context
            .as_ref()
            .map(|files| files.evaluate(Some(shared.effective), shared.version));
        let effective = evaluated.as_ref().unwrap_or(shared.effective);
        if sets_project_records {
            let records = trust::records(effective);
            active = trust::active(&trust::index(&records), dir, main);
        }
        // Select instructions by trust and byte budget. Discover skills along the same chain of
        // directories up to the project root.
        b.reading(KindId::CodexInstructions);
        let instructions = instructions::in_project(&folders.guidance, effective, active, b);
        b.reading(KindId::CodexSkills);
        let skills = skills::in_project(
            &folders.guidance,
            configs.iter().rev().map(|layer| layer.folder),
            effective,
            b,
        );
        kinds.extend([instructions, skills]);
        // MCP, plugins and tool-wide switches use trusted configuration layers. Check trust
        // separately for each directory's hooks, rules and subagents based on their source.
        if configs.iter().any(|layer| layer.trusted) {
            // Without a project configuration file, plugin and skill switches match the user's
            // setup page, so there's no need to read them again.
            let read_here = context.is_some().then(|| {
                b.reading(KindId::CodexPlugins);
                plugins::read(shared.home, effective, b)
            });
            let registry = read_here.as_ref().unwrap_or(shared.registry);
            // Relative paths in the user's servers and hooks resolve from the project directory.
            // Recompute them for each project.
            b.reading(KindId::CodexMcp);
            let all_mcp = mcp::kind(roots, shared.version, effective, registry, b);
            kinds.push(project_state::partition(all_mcp, shared.mcp, &mut restated));
            b.reading(KindId::CodexSubagents);
            let trusted = configs
                .iter()
                .filter(|layer| layer.trusted)
                .map(|layer| layer.folder.join(".codex"));
            let agents = subagents::kind(shared.home, trusted, b);
            kinds.push(project_state::partition(
                agents,
                shared.subagents,
                &mut restated,
            ));
            b.reading(KindId::CodexHooks);
            let hook_sources = configs
                .iter()
                .filter(|layer| layer.trusted)
                .map(layers::Layer::hooks);
            kinds.push(hooks::in_project(roots, hook_sources, effective, b));
            // Find hooks and bundled skills in this setup that the project configuration disables
            // or re-enables.
            b.reading(KindId::CodexHooks);
            let all_hooks = hooks::kind(roots, shared.home, effective, registry, b);
            let added_hooks = project_state::partition(all_hooks, shared.hooks, &mut restated);
            if let Some(own) = kinds.iter_mut().find(|kind| kind.id == KindId::CodexHooks) {
                own.items.extend(added_hooks.items);
                own.unread.extend(added_hooks.unread);
            }
            if let Some(registry) = &read_here {
                b.reading(KindId::CodexSkills);
                let all_skills = skills::kind(roots, shared.home, effective, registry, b);
                let added_skills =
                    project_state::partition(all_skills, shared.skills, &mut restated);
                if let Some(own) = kinds.iter_mut().find(|kind| kind.id == KindId::CodexSkills) {
                    own.items.extend(added_skills.items);
                }
                b.reading(KindId::CodexPlugins);
                let mut defined = shared.defined.clone();
                for (file, item) in crate::reading::setups::defined_by_file(&kinds) {
                    defined.entry(file).or_insert(item);
                }
                let all_plugins = plugins::kind(roots, registry, &defined, b);
                plugin_switches = project_state::plugin_switches(&all_plugins, shared.plugins);
                kinds.push(project_state::partition(
                    all_plugins,
                    shared.plugins,
                    &mut restated,
                ));
            }
            b.reading(KindId::CodexRules);
            let rules_here = rules::in_project(
                configs
                    .iter()
                    .filter(|layer| layer.trusted)
                    .map(|layer| layer.folder),
                b,
            );
            kinds.push(rules_here);
        }
        b.reading(KindId::CodexConfig);
        // Process configuration files last so lines that define named items can list the items read
        // earlier.
        let mut config_kind = Kind {
            id: KindId::CodexConfig,
            files: Vec::new(),
            items: Vec::new(),
            unread: Vec::new(),
        };
        for layer in &configs {
            for (folder, id, keys) in layer.files() {
                let found = config::in_project(
                    roots,
                    folder,
                    id,
                    (layer.trusted, keys, effective),
                    &kinds,
                    b,
                );
                config_kind.files.extend(found.files);
                config_kind.items.extend(found.items);
                config_kind.unread.extend(found.unread);
            }
        }
        config::startup::note(
            effective,
            shared.version,
            &super::context(b),
            &[shared.config, &config_kind],
            b,
        );
        settings = Some(effective.settings(&[shared.config, &config_kind]));
        kinds.push(config_kind);
        // Keep only nonempty kinds. Preserve the MCP kind ID when trusted layers cause MCP settings
        // to be recomputed. Health still needs to check the project context even if structural
        // errors invalidate every declaration.
        kinds.retain(|k| {
            k.id == KindId::CodexMcp
                || !k.items.is_empty()
                || !k.files.is_empty()
                || !k.unread.is_empty()
        });
        files_here = all_files::files_of(&kinds, b.take_touched(), shared.files, b);
    }
    Project {
        preview: b.preview.as_deref() == Some(dir),
        id: project_id(dir),
        name: project_name(dir),
        path: roots.display(dir),
        gone,
        trust: active,
        used: usage.is_some(),
        last_used: usage.flatten(),
        kinds,
        files: files_here,
        plugin_switches,
        inherited: Vec::new(),
        without_items: Vec::new(),
        restated,
        settings,
    }
}
