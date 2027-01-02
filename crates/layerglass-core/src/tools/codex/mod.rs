//! Each module describes one part of the Codex configuration. This module assembles the kinds into
//! setups for the report.
//!
//! During a scan, the Codex adapter calls `tool` to build the Codex part of the report. The Codex
//! documentation has no single list of kinds. AGENTS.md, memories, skills, MCP, and subagents
//! follow the order in the Customization overview
//! (<https://learn.chatgpt.com/docs/customization/overview>). Plugins, hooks, and rules each have
//! their own page. Configuration files from the Config file section come last. The documentation
//! starts at <https://learn.chatgpt.com/docs>.

/// Discovers, reads, and annotates files through the shared registry.
mod adapter;
/// Commands and output for individual reviews and changes.
mod agent;
/// Command titles and expanded scripts.
mod command;
/// Descriptions of settings and fields.
mod texts;
pub(super) use adapter::Codex;
/// The Codex app's project list contains the project folders added in the app.
mod app_projects;
/// Configuration files include `config.toml`, profiles, and machine configuration and requirements,
/// with one row per key.
mod config;
/// Hook handlers from `hooks.json`, `[hooks]` in configuration files, and plugins.
mod hooks;
/// User and project AGENTS.md files.
mod instructions;
/// MCP servers from `[mcp_servers]` in configuration files and from plugins.
mod mcp;
/// Directories where Codex stores generated memories.
mod memories;
/// Plugin switches in `[plugins]` and plugins installed in the cache directory.
mod plugins;
/// Projects where the user has used Codex or granted trust, and what each project adds.
mod project;
/// The provider and ChatGPT plan that handle requests.
mod provider;
/// Command rules in `rules/*.rules`.
mod rules;
/// Session records showing which directories Codex has started sessions in and when it last did so.
mod sessions;
/// Skills and legacy custom prompts.
mod skills;
/// Subagents in `agents/*.toml`.
mod subagents;
/// The version number read from the installation.
mod version;

use std::path::Path;

// `scan/open.rs` gets full-file annotations through `adapter.rs`, which calls `config::labels`.

use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{KindId, Setup, Tool, ToolHeading, ToolId};
use crate::reading::Builder;
use crate::reading::setups;

/// The variable that changes the Codex directory location (see "Config and state locations" in
/// <https://learn.chatgpt.com/docs/config-file/config-advanced>).
const HOME_VARIABLE: &str = "CODEX_HOME";

/// The machine configuration directory has lower precedence than user settings (see
/// <https://learn.chatgpt.com/docs/config-file/config-basic>). The path starts at the file system
/// root, which tests replace with a temporary directory.
const SYSTEM_FOLDER: &str = "etc/codex";

/// The location of user skills relative to the home directory (see
/// <https://learn.chatgpt.com/docs/build-skills>).
const USER_SKILLS: &str = ".agents/skills";

/// Files found in the Codex directory but absent from a project root. Projects keep configuration
/// in a `.codex` subdirectory, and the home directory contains the default `.codex` directory.
/// Neither is nested inside the Codex directory itself.
pub(crate) const OWN_FILES: [&str; 2] = ["config.toml", "auth.json"];

/// Subdirectories of the Codex directory to watch recursively. Codex reads the files inside them,
/// and new files can appear at any time.
const TREES: [&str; 7] = [
    "agents",
    "memories",
    "memories_v2",
    "plugins/cache",
    "prompts",
    "rules",
    "skills",
];

/// Names to watch directly under the Codex directory. Other entries such as `history.jsonl` and the
/// Codex database change constantly and contain no configuration. Each directory listed here is
/// watched recursively as soon as it exists.
const FOLDER_NAMES: [&str; 14] = [
    app_projects::STATE_FILE,
    "*.config.toml",
    "AGENTS.md",
    "AGENTS.override.md",
    "agents",
    "auth.json",
    "config.toml",
    "hooks.json",
    "memories",
    "memories_v2",
    "plugins",
    "prompts",
    "rules",
    "skills",
];

/// Identifies a Codex directory by the presence of `config.toml` or `auth.json` and the absence of
/// a `.codex` subdirectory. This rejects a home directory or project root added by mistake.
/// `setups.rs` uses this check when selecting manually added directories.
pub(crate) fn is_config_folder(folder: &Path) -> bool {
    OWN_FILES
        .iter()
        .any(|name| paths::real_file(&folder.join(name)).is_some())
        && paths::real_dir(&folder.join(".codex")).is_none()
}

/// Uses `roots` to find the Codex installation status, the version to display, and configuration
/// directories for the scan. Candidates come from the default `~/.codex`, `CODEX_HOME` in shell
/// files, and locations the user adds.
pub(crate) fn discover(
    roots: &Roots,
    evidence: &crate::model::ToolInstallation,
) -> (ToolHeading, Vec<setups::Found>) {
    let version = version::version(roots, evidence);
    let default = roots.home.join(".codex");
    let (found, unreadable) = setups::find(roots, default, HOME_VARIABLE, is_config_folder);
    let status = setups::status(version.as_deref(), &found, None, unreadable);
    (
        ToolHeading {
            id: ToolId::Codex,
            version,
            status,
        },
        found,
    )
}

/// Reads configuration from the directories found in the same discovery pass. Keeps the original
/// installation status when only shared skills are present and there's no evidence of Codex.
pub(crate) fn tool(
    roots: &Roots,
    b: &mut Builder,
    heading: ToolHeading,
    found: Vec<crate::tools::ProjectSetup>,
) -> Tool {
    // The presence of `~/.agents/skills` alone doesn't tell us which tool uses it.
    let setups = if heading.status.available() {
        // Machine configuration and user skills belong to no particular setup, so watch them once
        // here.
        b.watch_tree(roots.system_path(SYSTEM_FOLDER));
        b.watch_tree(roots.home.join(USER_SKILLS));
        found
            .into_iter()
            .map(|found| setup(roots, found, heading.version.as_deref(), b))
            .collect()
    } else {
        Vec::new()
    };
    Tool {
        id: heading.id,
        version: heading.version,
        status: heading.status,
        setups,
    }
}

/// Reads one Codex setup. `setup` identifies the directory and how it was found. `version` is the
/// installed CLI version. Registers configuration files first to see which plugins are enabled,
/// then reads the plugins before the kinds they contribute to. Builds the Plugins tab and
/// configuration file rows last because they need the items already read. The report lists kinds in
/// documentation order regardless of read order.
fn setup(
    roots: &Roots,
    setup: crate::tools::ProjectSetup,
    version: Option<&str>,
    b: &mut Builder,
) -> Setup {
    let found = setup.folder;
    let home = found.home;
    // In commands for this setup, `$CODEX_HOME` refers to this directory.
    b.config_dir.clone_from(&home);
    b.watch_names(home.clone(), &FOLDER_NAMES);
    b.watch_names(home.join("plugins"), &["cache"]);
    for tree in TREES {
        b.watch_tree(home.join(tree));
    }
    // Register configuration files first to see which plugins are enabled. Read plugins before the
    // items they supply.
    b.reading(KindId::CodexConfig);
    let credentials = b.native_credentials(&home.join("auth.json"));
    let files = config::files(roots, &home, b);
    let effective = files.evaluate(None, version);
    // Identify plugins and register their manifests here. Build the items for the Plugins tab
    // later.
    b.reading(KindId::CodexPlugins);
    let registry = plugins::read(&home, &effective, b);
    b.reading(KindId::CodexInstructions);
    let instructions = instructions::kind(&home, b);
    b.reading(KindId::CodexMemories);
    let memories = memories::kind(roots, &home, &effective, b);
    b.reading(KindId::CodexSkills);
    let skills = skills::kind(roots, &home, &effective, &registry, b);
    b.reading(KindId::CodexMcp);
    let mcp = mcp::kind(roots, version, &effective, &registry, b);
    b.reading(KindId::CodexSubagents);
    let subagents = subagents::kind(&home, std::iter::empty(), b);
    b.reading(KindId::CodexHooks);
    let hooks = hooks::kind(roots, &home, &effective, &registry, b);
    b.reading(KindId::CodexRules);
    let rules = rules::kind(&home, b);
    // Collect items from these kinds first so the plugin folder tree can show which items each file
    // defines.
    let before_plugins = [instructions, memories, skills, mcp, subagents];
    let defined = setups::defined_by_file(&before_plugins);
    // Return to plugins and configuration files to build their items. Attribute files read now to
    // those kinds too.
    b.reading(KindId::CodexPlugins);
    let plugins = plugins::kind(roots, &registry, &defined, b);
    b.reading(KindId::CodexConfig);
    // The `mcp_servers`, `hooks`, and `plugins` rows list the items they contain.
    // `before_plugins[3]` holds MCP.
    let config = config::kind(
        roots,
        &home,
        &files,
        &[&before_plugins[3], &hooks, &plugins],
        b,
    );
    config::startup::note(&effective, version, &context(b), &[&config], b);
    // Unpack the array into five variables again so the kinds can be reordered below to match the
    // documentation.
    let [instructions, memories, skills, mcp, subagents] = before_plugins;
    // Follow the order in the official documentation as described at the start of this file.
    let kinds = vec![
        instructions,
        memories,
        skills,
        mcp,
        subagents,
        plugins,
        hooks,
        rules,
        config,
    ];
    // Collect all files read by this setup for the "Source files" tab.
    let all_files = crate::reading::all_files::files_of(&kinds, b.take_touched(), &[], b);
    // Borrow the six setup kinds that projects use to identify changes and preserve sources.
    let kind_of = |id: KindId| kinds.iter().find(|k| k.id == id);
    let projects = match (
        kind_of(KindId::CodexHooks),
        kind_of(KindId::CodexSkills),
        kind_of(KindId::CodexConfig),
        kind_of(KindId::CodexMcp),
        kind_of(KindId::CodexPlugins),
        kind_of(KindId::CodexSubagents),
    ) {
        (Some(hooks), Some(skills), Some(config), Some(mcp), Some(plugins), Some(subagents)) => {
            let shared = project::Shared {
                home: &home,
                version,
                effective: &effective,
                registry: &registry,
                defined: &defined,
                files: &all_files,
                hooks,
                skills,
                config,
                mcp,
                plugins,
                subagents,
            };
            project::all(roots, &shared, b, &setup.records, &setup.projects)
        }
        _ => Vec::new(),
    };
    // Derive the ID from the tool name and directory path. Record the directory for that ID so the
    // app can look it up, for example when removing a manually added folder.
    let id = setup_id(&home);
    b.setup_homes.insert(id.clone(), home.clone());
    let login = provider::login(&home, roots, &effective, credentials);
    let provider = provider::detect(&effective, &login);
    Setup {
        id,
        how: found.how,
        home: roots.display(&home),
        global: roots.display(&home.join("config.toml")),
        provider: provider.as_ref().ok().cloned(),
        provider_issue: provider.err(),
        login: Some(login),
        kinds,
        files: all_files,
        projects,
    }
}

/// Links the setup, project diagnostics, and built-in skill switches through the same configuration
/// directory ID.
fn setup_id(home: &Path) -> String {
    ids::id('s', &["codex", &Builder::key(home)])
}

/// The setup and project for the current merged result. Issues detectable only after merging apply
/// only here because another project may override the same setting.
fn context(b: &Builder) -> crate::model::DefinitionContext {
    crate::model::DefinitionContext {
        setup: setup_id(&b.config_dir),
        project: b.project_dir.as_deref().map(crate::project_id),
    }
}
