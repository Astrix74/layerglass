//! The Claude Code reader discovers every setup on this Mac, reads each official kind, and combines
//! the results into one `Tool` in the report.
//!
//! The scan calls the Claude Code adapter's `read` method, which delegates to `tool`. For each
//! setup, `setup` calls the kind readers in a fixed order and registers files in `Builder`. Items
//! go in `Setup.kinds` and projects in `Setup.projects`. The adapter's `recognizes` method uses
//! `is_config_folder` to check manually added folders.
//!
//! Most functions in this directory take `roots` and `b`. The `roots` argument specifies where to
//! read, using the home folder and system root on a real Mac and temporary directories in tests.
//! The scan's `Builder`, `b`, registers each file and supplies its contents. Individual comments
//! omit these two arguments.
//!
//! See <https://code.claude.com/docs/en/claude-directory> (contents of `.claude`),
//! <https://code.claude.com/docs/en/features-overview> (kinds and order),
//! <https://code.claude.com/docs/en/env-vars> (`CLAUDE_CONFIG_DIR`), and
//! <https://code.claude.com/docs/en/managed-settings> (managed file locations).

/// Discovers, reads, and annotates files through the shared registry.
mod adapter;
/// Commands and output for individual reviews and changes.
mod agent;
/// Descriptions of settings and fields.
mod texts;
pub(super) use adapter::ClaudeCode;
/// Code intelligence from language servers supplied by plugins.
mod code_intelligence;
/// Checks Markdown front matter in project and plugin files.
mod header;
/// Hook handlers in settings files and plugins.
mod hooks;
/// Managed, personal, plugin, and project MCP servers.
mod mcp;
/// CLAUDE.md, its imports, and rules.
mod memory;
/// Cross-session messaging through `crossSessionInbound` in settings.
mod messaging;
/// Output styles.
mod output_styles;
/// Tracks installed and enabled plugins and their file locations. Other kinds get plugin content
/// here.
mod plugins;
/// Projects recorded in the global configuration file and what each project adds.
mod project;
/// The provider that answers requests for this setup.
mod provider;
/// Session records showing when Claude Code was last used in a project.
mod sessions;
/// Settings files, the global configuration file, shortcuts, and custom themes.
mod settings;
/// Skills and legacy commands.
mod skills;
/// Subagents.
mod subagents;
/// The version number from the installation path.
mod version;
/// Dynamic workflows saved as `.js` scripts.
mod workflows;

use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::model::ids;
use crate::model::{KindId, Setup, SetupHow, Tool, ToolHeading, ToolId};
use crate::reading::Builder;
use crate::reading::command::NoShell;
use crate::reading::setups;

/// The environment variable that relocates the Claude Code directory (see env-vars and
/// claude-directory).
const CONFIG_DIR_VARIABLE: &str = "CLAUDE_CONFIG_DIR";

/// Files found in Claude Code's own directory and absent from project roots. Excludes `CLAUDE.md`
/// because projects can have it too.
pub(crate) const OWN_FILES: [&str; 2] = ["settings.json", ".claude.json"];

/// Substitutes only documented path placeholders when passing arguments directly. See
/// <https://code.claude.com/docs/en/hooks#reference-scripts-by-path>.
const PATHS: NoShell = NoShell::Placeholders(&[
    "CLAUDE_PROJECT_DIR",
    "CLAUDE_PLUGIN_ROOT",
    "CLAUDE_PLUGIN_DATA",
]);

/// Commands can reference the current configuration and project. Plugins can also reference their
/// own installation and data directories. See
/// <https://code.claude.com/docs/en/plugins-reference#environment-variables>.
fn command_variables(
    b: &Builder,
    plugin: Option<(&Path, PathBuf)>,
) -> Vec<(&'static str, Option<PathBuf>)> {
    let mut variables = vec![
        ("HOME", Some(b.roots().home.clone())),
        (CONFIG_DIR_VARIABLE, Some(b.config_dir.clone())),
        ("CLAUDE_PROJECT_DIR", b.project_dir.clone()),
    ];
    if let Some((root, data)) = plugin {
        variables.push(("CLAUDE_PLUGIN_ROOT", Some(root.to_owned())));
        variables.push(("CLAUDE_PLUGIN_DATA", Some(data)));
    }
    variables
}

/// Checks whether a manually added folder is Claude Code's own folder. Requires `settings.json` or
/// `.claude.json` and rejects folders containing a `.claude` folder. The home folder also has
/// `.claude.json`. Both the home folder and projects contain a `.claude` folder, which Claude
/// Code's own folder lacks. This catches accidental selections of the home folder or a project
/// root.
pub(crate) fn is_config_folder(folder: &Path) -> bool {
    OWN_FILES
        .iter()
        .any(|name| paths::real_file(&folder.join(name)).is_some())
        && paths::real_dir(&folder.join(".claude")).is_none()
}

/// The managed directory under the system root on macOS (see managed-settings).
#[cfg(unix)]
const MANAGED_FOLDER: &str = "Library/Application Support/ClaudeCode";
/// Claude Code file policies on Windows. The file reader makes no assumptions about registry
/// sources.
#[cfg(windows)]
const MANAGED_FOLDER: &str = "Program Files/ClaudeCode";

/// Builds a path in the managed directory, as in `managed_path(roots, "CLAUDE.md")`. The path `rel`
/// is relative to that directory. An empty string selects the directory itself. All kind readers
/// build paths here so only `MANAGED_FOLDER` specifies the directory location.
pub(crate) fn managed_path(roots: &Roots, rel: &str) -> PathBuf {
    roots.system_path(MANAGED_FOLDER).join(rel)
}

/// Subdirectories Claude Code reads recursively in its own directory. Watches each entire tree
/// because new files can appear at any time.
const TREES: [&str; 10] = [
    "agent-memory",
    "agents",
    "commands",
    "output-styles",
    "plugins/cache",
    "plugins/marketplaces",
    "rules",
    "skills",
    "themes",
    "workflows",
];

/// Names to watch directly inside Claude Code's directory. Skips other files such as session logs
/// and `history.jsonl` because they change constantly and contain no configuration. Watches listed
/// directories recursively once they appear.
const FOLDER_NAMES: [&str; 15] = [
    ".credentials.json",
    ".claude.json",
    "CLAUDE.md",
    "agent-memory",
    "agents",
    "commands",
    "keybindings.json",
    "output-styles",
    "plugins",
    "remote-settings.json",
    "rules",
    "settings.json",
    "skills",
    "themes",
    "workflows",
];

/// Gets Claude Code's installation status, display version, and candidate configuration directories
/// from `roots` so the tool can appear at startup. Later scans reuse candidates from the default
/// `~/.claude`, `CLAUDE_CONFIG_DIR` in shell files, and locations the user added.
pub(crate) fn discover(roots: &Roots) -> (ToolHeading, Vec<setups::Found>) {
    let version = version::version(roots);
    let default = roots.home.join(".claude");
    let (found, unreadable) = setups::find(roots, default, CONFIG_DIR_VARIABLE, is_config_folder);
    let global = roots.home.join(".claude.json");
    let status = setups::status(version.as_deref(), &found, Some(&global), unreadable);
    (
        ToolHeading {
            id: ToolId::ClaudeCode,
            version: version.as_deref().map(crate::redact::mask),
            status,
        },
        found,
    )
}

/// The default configuration and other configurations keep their global files in different
/// locations.
fn global_path(roots: &Roots, found: &setups::Found) -> PathBuf {
    match found.how {
        SetupHow::Default => roots.home.join(".claude.json"),
        _ => found.home.join(".claude.json"),
    }
}

/// Reads all projects, components, and sources from the configuration directories just checked.
/// Reuses the installation status from the same discovery pass.
pub(crate) fn tool(
    roots: &Roots,
    b: &mut Builder,
    heading: ToolHeading,
    found: Vec<crate::tools::ProjectSetup>,
) -> Tool {
    b.watch_tree(roots.system_path(MANAGED_FOLDER));
    let setups = found
        .into_iter()
        .map(|f| setup(roots, f, heading.version.as_deref(), b))
        .collect();
    Tool {
        id: heading.id,
        version: heading.version,
        status: heading.status,
        setups,
    }
}

/// Reads one setup. The directory and discovery method come from `found`. Returns a `Setup` for the
/// report with the provider, kinds in official order, all files read, and recorded projects.
///
/// Registers settings files first because they identify enabled plugins. Reads plugins next, then
/// each kind, counting contributions only from enabled plugins. Reads settings rows last so they
/// can link to the selected style and the hooks they contain. Builds the plugins tab after the
/// other kinds so its directory can show what each file defines. Calls `b.reading` before each kind
/// to attribute subsequent file registrations to that kind in the "Source files" tab. The report
/// follows the official order regardless of read order.
fn setup(
    roots: &Roots,
    setup: crate::tools::ProjectSetup,
    version: Option<&str>,
    b: &mut Builder,
) -> Setup {
    let global = global_path(roots, &setup.folder);
    let found = setup.folder;
    let home = found.home;
    // In commands, `$CLAUDE_CONFIG_DIR` refers to this setup's directory. Calling `clone_from`
    // assigns a copy.
    b.config_dir.clone_from(&home);
    // Watch relevant names in the setup and plugin directories and entire subtrees that Claude Code
    // reads recursively.
    b.watch_names(home.clone(), &FOLDER_NAMES);
    b.watch_names(home.join("plugins"), &plugins::FOLDER_NAMES);
    for tree in TREES {
        b.watch_tree(home.join(tree));
    }
    // Read settings files first to identify enabled plugins. Read plugins before the content they
    // supply.
    b.reading(KindId::Settings);
    let credentials = b.native_credentials(&home.join(".credentials.json"));
    let files = settings::files(roots, &home, &global, b);
    let effective = settings::resolve(&files, None);
    b.reading(KindId::Plugins);
    let registry = plugins::read(&home, &effective, version, b);
    b.reading(KindId::ClaudeMd);
    let instruction_options = memory::Options::read(&effective, version);
    let (memory, selection) = memory::kind(roots, &home, instruction_options, b);
    b.reading(KindId::OutputStyles);
    let output_styles = output_styles::kind(roots, &home, &effective, &registry, b);
    b.reading(KindId::Skills);
    let skills = skills::kind(roots, &home, &files, &effective, &registry, b);
    b.reading(KindId::CodeIntelligence);
    let code_intelligence = code_intelligence::kind(&registry, b);
    b.reading(KindId::Mcp);
    let mcp = mcp::kind(roots, &home, &files, &effective, &registry, b);
    b.reading(KindId::Subagents);
    let subagents = subagents::kind(roots, &home, &registry, &skills, &effective, b);
    b.reading(KindId::Workflows);
    let workflows = workflows::kind(&home, &registry, b);
    b.reading(KindId::Hooks);
    let mut hooks = hooks::kind(roots, &home, &files, &effective, &registry, b);
    hooks::append_conditional(
        &mut hooks,
        [&skills, &subagents],
        &effective,
        &registry,
        None,
        b,
    );
    // Build settings after the kinds they link to so rows can point to the items they select or
    // contain.
    b.reading(KindId::Settings);
    let plugin_settings = plugins::plugin_theme_items(&registry, b);
    let settings = settings::kind(
        &files,
        &home,
        roots,
        &output_styles,
        &hooks,
        plugin_settings,
        b,
    );
    let messaging = messaging::kind(&settings);
    // Follow the official order, with settings last (see features-overview).
    let mut kinds = vec![
        memory,
        output_styles,
        skills,
        code_intelligence,
        mcp,
        subagents,
        workflows,
        messaging,
        hooks,
    ];
    // Build the plugin folder view after these kinds so it can show what each file defines.
    let defined = setups::defined_by_file(&kinds);
    // Malformed settings files prevent reading plugin switches. Report this on the plugins tab too.
    let unread = settings.unread.clone();
    b.reading(KindId::Plugins);
    kinds.push(plugins::kind(roots, &registry, &defined, unread, b));
    kinds.push(settings);
    // Every file read for this setup goes on the "Source files" tab.
    let all_files = crate::reading::all_files::files_of(&kinds, b.take_touched(), &[], b);
    // Derive the ID from the directory path so it stays the same across reads.
    let id = ids::id('s', &["claudeCode", &Builder::key(&home)]);
    b.setup_homes.insert(id.clone(), home.clone());
    let kind_of = |id: KindId| kinds.iter().find(|k| k.id == id);
    // The project page uses skills, output styles, MCP servers, hooks, settings, and subagents. All
    // six are already in `kinds` above. The `_` branch just avoids `expect`.
    let projects = match (
        kind_of(KindId::Skills),
        kind_of(KindId::OutputStyles),
        kind_of(KindId::Mcp),
        kind_of(KindId::Hooks),
        kind_of(KindId::Settings),
        kind_of(KindId::Subagents),
    ) {
        (Some(skills), Some(styles), Some(mcp), Some(hooks), Some(settings), Some(agents)) => {
            let shared = project::Shared {
                version,
                home: &home,
                files: &files,
                read: &all_files,
                registry: &registry,
                skills,
                agents,
                styles,
                mcp,
                hooks,
                settings,
                memory: &selection,
            };
            project::all(roots, &shared, b, &setup.records, &setup.projects)
        }
        _ => Vec::new(),
    };
    let login = provider::login(b, roots, &files, &global, credentials);
    let provider = provider::detect(b, &files, &effective, &login);
    Setup {
        id,
        how: found.how,
        home: roots.display(&home),
        global: roots.display(&global),
        provider: provider.as_ref().ok().cloned(),
        provider_issue: provider.err(),
        login: Some(login),
        kinds,
        files: all_files,
        projects,
    }
}
