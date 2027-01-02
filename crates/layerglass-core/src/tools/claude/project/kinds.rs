//! Calls each kind's `in_project` in the same order as the tool page. Project additions go in
//! `Project.kinds` and setup items that differ in this project go in `Project.restated`. Registers
//! project directories and names to watch so new files trigger a reread. After listing projects,
//! `project/mod.rs` calls `project` here for each one.
//!
//! See <https://code.claude.com/docs/en/claude-directory>.

use std::path::Path;

use super::{Shared, Trust, project_id, project_name};
use crate::fs::paths::{self, Roots};
use crate::model::{Item, Kind, KindId, Project};
use crate::reading::Builder;
use crate::reading::all_files;
use crate::sources::repo;
use crate::tools::claude::{
    code_intelligence, hooks, mcp, memory, messaging, output_styles, plugins, settings, skills,
    subagents, workflows,
};

/// Watches entire project subtrees where new files may appear. Also watches each file read
/// individually.
const WATCHED: [&str; 7] = [
    ".claude/agent-memory",
    ".claude/agent-memory-local",
    ".claude/agents",
    ".claude/commands",
    ".claude/output-styles",
    ".claude/skills",
    ".claude/workflows",
];
/// Names directly in the project directory whose appearance can affect the result. Other entries
/// there have no effect.
const NAMES_IN_FOLDER: [&str; 6] = [
    ".claude",
    ".mcp.json",
    WORKTREE_INCLUDE,
    "AGENTS.md",
    "CLAUDE.local.md",
    "CLAUDE.md",
];
/// This file in the project root lists Git-ignored files to copy from the main checkout to a new
/// worktree (see claude-directory). It defines no items for any kind and appears only in the
/// project's "Source files" tab.
const WORKTREE_INCLUDE: &str = ".worktreeinclude";

/// Names to watch in the project's `.claude` directory.
const NAMES_IN_CLAUDE: [&str; 12] = [
    "AGENTS.md",
    "CLAUDE.md",
    "agent-memory",
    "agent-memory-local",
    "agents",
    "commands",
    "output-styles",
    "rules",
    "settings.json",
    "settings.local.json",
    "skills",
    "workflows",
];

/// Reads declarations according to the project's trust and approval records while the directory
/// exists. Keeps the name and session records for directories that are no longer valid.
pub(super) fn project(
    roots: &Roots,
    dir: &Path,
    trust: Trust,
    record: &super::Record,
    shared: &Shared,
    b: &mut Builder,
) -> Project {
    let used = record.used;
    let gone = paths::real_dir(dir).is_none();
    let id = project_id(dir);
    let name = project_name(dir);
    let path = roots.display(dir);
    let last_used = record.last_used;
    if gone {
        return Project {
            preview: b.preview.as_deref() == Some(dir),
            id,
            name,
            path,
            gone,
            trust: trust.shown,
            used,
            last_used,
            kinds: Vec::new(),
            files: Vec::new(),
            plugin_switches: Vec::new(),
            inherited: Vec::new(),
            without_items: Vec::new(),
            restated: Vec::new(),
            settings: None,
        };
    }
    // Resolve `$CLAUDE_PROJECT_DIR` and relative paths in commands against this project.
    b.project_dir = Some(dir.to_path_buf());
    // Watch every directory read up to the repository root, including the main checkout's root
    // where local settings may reside.
    for folder in repo::folders_up(roots, dir) {
        for tree in WATCHED {
            b.watch_tree(folder.join(tree));
        }
        b.watch_names(folder.join(".claude"), &NAMES_IN_CLAUDE);
    }
    let repository = repo::of(roots, dir);
    if let Some(repo) = &repository {
        b.watch_names(repo.main.join(".claude"), &NAMES_IN_CLAUDE);
    }
    b.watch_names(dir.to_path_buf(), &NAMES_IN_FOLDER);
    // Unpack `shared` into variables. The expression `*shared` copies the references inside.
    let Shared {
        home,
        version,
        files,
        read: setup_read,
        registry,
        skills: setup_skills,
        agents: setup_agents,
        styles: setup_styles,
        mcp: setup_mcp,
        hooks: setup_hooks,
        settings: setup_settings,
        memory: setup_memory,
    } = *shared;
    // Follow the tool page order. Read settings files and plugins first and settings rows last.
    b.reading(KindId::Settings);
    let own = settings::project_files(roots, dir, trust, b);
    let root = repository.as_ref().map_or(dir, |repo| repo.root.as_path());
    let effective = settings::resolve(files, Some((&own, trust, &roots.home, root)));
    b.reading(KindId::Plugins);
    let here = plugins::in_project(home, dir, trust.own, &effective, registry, version, b);
    let available_styles = available(setup_styles, &here.switches);
    let available_skills = available(setup_skills, &here.switches);
    let available_mcp = available(setup_mcp, &here.switches);
    b.reading(KindId::ClaudeMd);
    let (memory, memory_here) = memory::in_project(
        roots,
        home,
        dir,
        &effective,
        setup_memory,
        record.external_approved,
        b,
    );
    b.reading(KindId::OutputStyles);
    let picked = effective.text("outputStyle");
    let (styles, mut restated) =
        output_styles::in_project(dir, &available_styles, picked, &here.only_here, b);
    b.reading(KindId::Skills);
    let (skills, skills_here) = skills::in_project(
        roots,
        dir,
        &effective,
        &available_skills,
        &here.only_here,
        b,
    );
    restated.extend(skills_here);
    restated.extend(memory_here);
    b.reading(KindId::CodeIntelligence);
    let code_intelligence = code_intelligence::in_project(&here.only_here, b);
    b.reading(KindId::Mcp);
    let (mcp, servers_here) = mcp::in_project(
        roots,
        dir,
        files,
        &effective,
        &available_mcp,
        registry,
        &here.only_here,
        &record.name,
        b,
    );
    restated.extend(servers_here);
    b.reading(KindId::Subagents);
    // Preloaded skills can come from the setup or the project.
    let both_skills = both(setup_skills, &skills);
    let mut subagents = subagents::in_project(
        roots,
        home,
        dir,
        &both_skills,
        &here.only_here,
        &effective,
        b,
    );
    let mut all_agents = available(setup_agents, &here.switches);
    let setup_agent_count = all_agents.items.len();
    all_agents.items.extend(subagents.items.iter().cloned());
    all_agents.items = subagents::settle(all_agents.items);
    for item in &all_agents.items[..setup_agent_count] {
        if setup_agents
            .items
            .iter()
            .any(|original| original.id == item.id && original != item)
        {
            restated.push(item.clone());
        }
    }
    subagents
        .items
        .clone_from_slice(&all_agents.items[setup_agent_count..]);
    b.reading(KindId::Workflows);
    let workflows = workflows::in_project(dir, &here.only_here, b);
    b.reading(KindId::Hooks);
    let mut hooks = hooks::in_project(roots, &effective, &own, registry, &here.only_here, home, b);
    hooks::append_conditional(
        &mut hooks,
        [&skills, &subagents],
        &effective,
        &here.only_here,
        Some(hooks::ProjectTrust {
            global: files.global.as_deref(),
            covered: trust.covered(),
        }),
        b,
    );
    let hooks_here = hooks::restated_in_project(
        setup_hooks,
        &effective,
        registry,
        &here.only_here,
        &restated,
        &all_agents,
        b,
    );
    restated.extend(hooks_here);
    b.reading(KindId::Settings);
    // Project settings can select a style from either the setup or the project.
    let both_styles = both(setup_styles, &styles);
    let available_settings = available(setup_settings, &here.switches);
    let plugin_settings = plugins::plugin_theme_items(&here.only_here, b);
    let mut theme_settings = available_settings.clone();
    theme_settings.items.extend(plugin_settings.iter().cloned());
    let mut settings =
        settings::in_project(roots, &theme_settings, &own, trust, &both_styles, &hooks, b);
    settings
        .files
        .extend(plugin_settings.iter().map(|item| item.file.clone()));
    settings.items.extend(plugin_settings);
    let mut setting_rows = both(&available_settings, &settings);
    setting_rows.files = available_settings
        .files
        .iter()
        .chain(&settings.files)
        .cloned()
        .collect();
    let effective_settings = settings::project_settings(&effective, &setting_rows, files, &own, b);
    // Cross-session messaging uses a single settings key. Extract it from project settings just as
    // on the tool page.
    let messaging = messaging::kind(&settings);
    b.reading(KindId::Plugins);
    let plugins = plugins::kind_in_project(roots, &here.only_here, b);
    let mut kinds = vec![
        memory,
        styles,
        skills,
        code_intelligence,
        mcp,
        subagents,
        workflows,
        messaging,
        hooks,
        plugins,
        settings,
    ];
    // Register `.worktreeinclude` only in "Source files" because it belongs to no kind.
    let include = dir.join(WORKTREE_INCLUDE);
    if paths::real_file(&include).is_some() {
        b.reading_no_kind();
        b.file(&include);
    }
    // Keep only kinds with content.
    kinds.retain(|k| !k.items.is_empty() || !k.files.is_empty() || !k.unread.is_empty());
    // Include every file read for this project on the "Source files" tab.
    let files_here = all_files::files_of(&kinds, b.take_touched(), setup_read, b);
    Project {
        preview: b.preview.as_deref() == Some(dir),
        id,
        name,
        path,
        gone,
        trust: trust.shown,
        used,
        last_used,
        kinds,
        files: files_here,
        plugin_switches: here.switches,
        inherited: Vec::new(),
        without_items: Vec::new(),
        restated,
        settings: Some(effective_settings),
    }
}

/// Combines setup and project items of the same kind so name lookups find both.
fn both(setup: &Kind, project: &Kind) -> Kind {
    let items: Vec<Item> = setup.items.iter().chain(&project.items).cloned().collect();
    Kind {
        id: setup.id,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

/// Filters candidates by project plugin switches before resolving conflicts among servers or skills
/// with matching names or among forced output styles.
fn available(kind: &Kind, switches: &[crate::model::PluginSwitch]) -> Kind {
    let mut copy = kind.clone();
    copy.items.retain(|item| {
        item.plugin.as_ref().is_none_or(|plugin| {
            !switches
                .iter()
                .any(|switch| switch.plugin == *plugin && !switch.on)
        })
    });
    copy
}
