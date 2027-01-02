//! Registers the files ZCode reads. Rules use registration order directly. Earlier registrations
//! take precedence for skills and commands, later ones for personal and project subagents. Searches
//! for configuration and extensions stop at the nearest Git root or, without a repository, the
//! current directory. See <https://zcode.z.ai/cn/docs/agents>,
//! <https://zcode.z.ai/cn/docs/skill>, and <https://zcode.z.ai/cn/docs/mcp-services>. Ancestor
//! traversal follows
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/packages/shared/src/workspace-hook-config.ts>.
//! Instruction lookup follows
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/context/index.ts>.
use super::configs::{self, Config, Place};
use super::configured::{self, Storage};
use super::definitions::Gap;
use super::extensions::Extensions;
use super::plugins::{self, Plugins, Store};
use crate::fs::paths;
use crate::model::{
    ReferenceProblem,
    declaration::{Category, Reason, Scope, State},
};
use crate::sources::{Discovery, Fact, enclosing_repository};
use std::path::{Path, PathBuf};

/// Maximum directories to check for instructions, starting with the current directory.
const MAX_ANCESTORS: usize = 32;

/// Sources passed to the rules after registration.
#[derive(Default)]
pub(super) struct Sources {
    /// The personal configuration file `cli/config.json`.
    pub personal: Option<Config>,
    /// Project configurations from farthest to nearest. Later ones take precedence.
    pub project: Vec<Config>,
    /// The personal MCP compatibility file.
    pub personal_mcp: Option<usize>,
    /// The MCP compatibility file in the current directory.
    pub project_mcp: Option<usize>,
    /// The state file that disables subagents.
    pub agents_state: Option<usize>,
    pub providers: Option<usize>,
    /// Instructions to concatenate, personal first and project second.
    pub instructions: Vec<usize>,
    pub extensions: Extensions,
    pub plugins: Plugins,
    /// Sources declared in personal configuration that couldn't be expanded.
    pub gaps: Vec<Gap>,
}

/// The search range for project configuration and extensions, from nearest to farthest.
pub(super) fn chain(roots: &crate::Roots, project: &Path) -> Vec<PathBuf> {
    let Some(top) = enclosing_repository(roots, project, false) else {
        return vec![project.to_path_buf()];
    };
    roots
        .ancestors(project)
        .take_while(|dir| dir.starts_with(&top))
        .collect()
}

/// Registers the personal directory, compatibility directories, project directories, and plugins in
/// order. Plugin skills and commands come last because they have the lowest priority.
pub(super) fn collect(scan: &mut Discovery<'_>, project: Option<&Path>) -> Sources {
    let mut found = Sources::default();
    let user_home = scan.roots.home.clone();
    let home = scan
        .home
        .map_or_else(|| user_home.join(".zcode"), Path::to_path_buf);
    let shared = user_home.join(".agents");
    let store = personal(scan, &mut found, &home);

    scan.layer(Scope::Compatibility, shared.clone());
    found.personal_mcp = scan.register_file_index("mcp.json", Category::Mcp);
    found.extensions.shared(scan);
    if let Some(project) = project {
        in_project(scan, &mut found, project, &home, &shared);
    }
    found.plugins = plugins::collect(
        scan,
        store.as_ref(),
        found.personal.as_ref(),
        &found.project,
        &mut found.extensions,
    );
    found
}

/// Project instructions, configuration, and extensions. `home` is ZCode's personal directory.
/// `shared` is the directory shared with other tools.
fn in_project(
    scan: &mut Discovery<'_>,
    found: &mut Sources,
    project: &Path,
    home: &Path,
    shared: &Path,
) {
    instruction(scan, found, project);
    let mut layers = Vec::new();
    for dir in chain(scan.roots, project) {
        let current = dir == project;
        let (scope, place) = if current {
            (Scope::Project, Place::Current)
        } else {
            (Scope::Parent, Place::Outer)
        };
        scan.layer(scope, dir.clone());
        let outer = configs::open(scan, "zcode.json", Place::Outer);
        let native = dir.join(".zcode");
        scan.layer(scope, native.clone());
        let own = configs::open(scan, "config.json", place);
        layers.push([outer, own]);
        // If the repository contains the home folder, the personal directory is already registered.
        if !same_folder(&native, home) {
            found.extensions.shared(scan);
            if current {
                found.extensions.agents(scan);
            }
        }
        let compatible = dir.join(".agents");
        if !same_folder(&compatible, shared) {
            scan.layer(scope, compatible);
            if current {
                found.project_mcp = scan.register_file_index("mcp.json", Category::Mcp);
            }
            found.extensions.shared(scan);
        }
    }
    found.project = layers.into_iter().rev().flatten().flatten().collect();
}

/// Registers the personal configuration directory, starting with `skills.roots`. Once storage
/// moves, the original subagents are no longer read. Returns the plugin directory, which moves with
/// storage, or nothing if it's unreadable.
fn personal(scan: &mut Discovery<'_>, found: &mut Sources, home: &Path) -> Option<Store> {
    scan.layer(Scope::Personal, home.to_path_buf());
    found
        .instructions
        .extend(scan.register_file_index("AGENTS.md", Category::Instructions));
    found.personal = configs::open(scan, "cli/config.json", Place::Personal);
    found.providers = scan.register_file_index("v2/provider_config.json", Category::Providers);
    let mut storage = Storage::Default;
    if let Some(config) = &found.personal {
        configured::skill_roots(scan, config, &mut found.extensions, &mut found.gaps);
        storage = configured::storage(scan, config, home);
        if let Storage::Moved(dir) = &storage {
            let first = scan.catalog.files.len();
            scan.layer(Scope::Configured, dir.clone());
            found.extensions.agents(scan);
            found.agents_state =
                scan.register_file_index("v2/agents-state.json", Category::Settings);
            scan.declared_by(first, config.file);
        }
    }
    scan.layer(Scope::Personal, home.to_path_buf());
    found.extensions.shared(scan);
    if matches!(storage, Storage::Default) {
        found.extensions.agents(scan);
        found.agents_state = scan.register_file_index("v2/agents-state.json", Category::Settings);
        return Some(plugin_store(Scope::Personal, home));
    }
    let mut unused = Extensions::default();
    unused.agents(scan);
    for entry in unused.entries {
        let name = entry
            .id
            .unwrap_or_else(|| scan.catalog.entry_name(entry.file));
        let fact = Fact::new(
            Category::Agents,
            &name,
            State::Disabled,
            Reason::NotRead,
            None,
        );
        scan.record(entry.file, fact);
    }
    match storage {
        Storage::Moved(dir) => Some(plugin_store(Scope::Configured, &dir)),
        _ => None,
    }
}

/// The plugin storage directory. If the storage directory itself isn't named `cli`, plugins live in
/// its `cli` subdirectory.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/bootstrap/src/app/paths.ts>
fn plugin_store(scope: Scope, storage: &Path) -> Store {
    let cli = if storage.ends_with("cli") {
        storage.to_path_buf()
    } else {
        storage.join("cli")
    };
    Store {
        scope,
        dir: cli.join("plugins"),
    }
}

/// Uses only the nearest `AGENTS.md` for project instructions. Searches upward to the repository
/// root and continues upward if there's no repository. Skips broken links and directories of the
/// same name and keeps searching.
fn instruction(scan: &mut Discovery<'_>, found: &mut Sources, project: &Path) {
    let top = enclosing_repository(scan.roots, project, false);
    let dirs: Vec<_> = scan
        .roots
        .ancestors(project)
        .take(MAX_ANCESTORS)
        .take_while(|dir| top.as_ref().is_none_or(|top| dir.starts_with(top)))
        .collect();
    for dir in dirs {
        let scope = if dir == project {
            Scope::Project
        } else {
            Scope::Parent
        };
        scan.layer(scope, dir);
        let Some(file) = scan.register_file_index("AGENTS.md", Category::Instructions) else {
            continue;
        };
        found.instructions.push(file);
        if !matches!(
            scan.catalog.files[file].problem,
            Some(ReferenceProblem::BrokenLink | ReferenceProblem::WrongType)
        ) {
            return;
        }
    }
}

/// Checks whether two paths refer to the same directory, including through symbolic links.
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || paths::real_dir(a).is_some_and(|real| Some(real) == paths::real_dir(b))
}
