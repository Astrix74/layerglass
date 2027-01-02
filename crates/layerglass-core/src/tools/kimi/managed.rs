//! Administrators distribute configuration, policies, instructions, MCP servers and plugins in the
//! system directory. Links are rejected. On Unix, the administrator must own each entry, and group
//! and other write permissions are forbidden. One unsafe entry disqualifies the whole plugin.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts>
/// How errors in trusted files affect startup as a whole.
mod health;
use super::configs::Configs;
use super::directories::register;
use super::plugins::{self, Found};
use super::policy::{self, Policy};
use super::toml::{self, Loaded};
use crate::format::shape::Shape;
use crate::fs::{disk, read_scope};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, Fact, TreeRules};
pub(super) use health::conclude;
use std::path::{Path, PathBuf};

/// The system directory on each platform.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPolicyService.ts#L73-L77>
const ROOT: &str = if cfg!(target_os = "macos") {
    "Library/Application Support/Kimi/Code"
} else if cfg!(windows) {
    "Program Files/Kimi/Code"
} else {
    "etc/kimi/code"
};

/// The subdirectory for plugins, with one directory per plugin.
const PLUGINS: &str = "plugins";

/// Maximum files to check per plugin to avoid spending too long in unusually large directories.
/// Leaves the outcome undecided if the limit is exceeded.
const PLUGIN_FILES: usize = 20_000;

/// Contents of the system directory used to determine what takes effect.
#[derive(Default)]
pub(super) struct Managed {
    pub policy: Policy,
    pub instructions: Vec<usize>,
    pub mcp: Option<usize>,
    /// Plugins that meet the requirements, sorted by directory name.
    pub plugins: Vec<Found>,
}

/// Registers files in the system directory and adds their configuration to `configs`.
pub(super) fn collect(scan: &mut Discovery<'_>, configs: &mut Configs) -> Managed {
    let root = scan.roots.system_path(ROOT);
    scan.layer(Scope::Managed, root.clone());
    let owner = owner(&scan.roots.system);
    let open = intact(&root, owner);
    let mut found = Managed::default();

    let mut files: Vec<usize> = register(scan, "config.toml", Category::Settings)
        .into_iter()
        .collect();
    files.extend(folder(scan, "config.d", Category::Settings, ".toml"));
    for file in files {
        if accepted(scan, file, open, owner) {
            configs.add(scan, file, true);
        }
    }
    configs.validate_managed();
    if let Some(file) = register(scan, "policy.toml", Category::Permissions)
        && accepted(scan, file, open, owner)
    {
        found.policy = restrictions(scan, file);
    }
    let mut files: Vec<usize> = register(scan, "AGENTS.md", Category::Instructions)
        .into_iter()
        .collect();
    files.extend(folder(scan, "rules", Category::Instructions, ".md"));
    for file in files {
        if accepted(scan, file, open, owner) {
            found.instructions.push(file);
        }
    }
    found.mcp =
        register(scan, "mcp.json", Category::Mcp).filter(|&file| accepted(scan, file, open, owner));
    found.plugins = plugins(scan, &root, open, owner);
    found
}

/// Registers plugins in the system directory and returns those that meet the requirements. Kimi
/// ignores directories whose names start with a dot.
fn plugins(scan: &mut Discovery<'_>, root: &Path, open: bool, owner: Option<u32>) -> Vec<Found> {
    let open = open && intact(&root.join(PLUGINS), owner);
    let mut found = Vec::new();
    if open {
        missing_manifests(scan, root, owner);
    }
    for plugin in plugins::find(scan, PLUGINS) {
        let name = plugin.folder.file_name().unwrap_or_default();
        let obstacle = if name.as_encoded_bytes().starts_with(b".") {
            Some((State::Disabled, Reason::NotRead))
        } else if open {
            obstacle(&plugin.folder, owner)
        } else {
            Some((State::Disabled, Reason::UnsafePermissions))
        };
        match obstacle {
            None => found.push(plugin),
            Some((state, reason)) => skipped(scan, plugin.file, state, reason),
        }
    }
    found
}

/// A missing manifest in a trusted plugin directory also prevents startup. In that case, records
/// the error on the directory itself.
/// <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/managedPolicy/managedPlugins.ts#L229-L247>
fn missing_manifests(scan: &mut Discovery<'_>, root: &Path, owner: Option<u32>) {
    let dir = root.join(PLUGINS);
    let Ok(names) = disk::read_dir(&dir) else {
        return;
    };
    for name in names.take(crate::sources::ENTRY_LIMIT).flatten() {
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let folder = dir.join(name);
        if disk::look(&folder) != disk::Seen::Dir
            || !plugins::NAMES
                .iter()
                .all(|name| crate::fs::paths::missing(&folder.join(name)))
            || obstacle(&folder, owner).is_some()
        {
            continue;
        }
        let file = scan.catalog.files.len();
        scan.fixed(folder, Category::Plugins, None);
        if file < scan.catalog.files.len() {
            skipped(scan, file, State::Invalid, Reason::InvalidDeclaration);
        }
    }
}

/// Checks each entry in a plugin directory and returns the reason Kimi skips the plugin. Returns no
/// result if all entries meet the requirements.
fn obstacle(folder: &Path, owner: Option<u32>) -> Option<(State, Reason)> {
    let unknown = Some((State::Unconfirmed, Reason::IncompleteSource));
    let mut pending: Vec<PathBuf> = vec![folder.to_owned()];
    let mut seen = 0;
    while let Some(path) = pending.pop() {
        seen += 1;
        if seen > PLUGIN_FILES {
            return unknown;
        }
        if !intact(&path, owner) {
            return Some((State::Disabled, Reason::UnsafePermissions));
        }
        if disk::look(&path) != disk::Seen::Dir {
            continue;
        }
        let Ok(names) = disk::read_dir(&path) else {
            return unknown;
        };
        for name in names {
            let Ok(name) = name else {
                return unknown;
            };
            pending.push(path.join(name));
        }
    }
    None
}

/// Registers files in one subdirectory in name order.
fn folder(scan: &mut Discovery<'_>, name: &str, kind: Category, suffix: &str) -> Vec<usize> {
    let first = scan.catalog.files.len();
    let patterns = [suffix];
    let rules = TreeRules {
        max_depth: Some(0),
        allow_shared: false,
        ..TreeRules::new(&patterns)
    };
    scan.tree(name, kind, rules);
    (first..scan.catalog.files.len()).collect()
}

/// Returns true if both the file and its directory meet the requirements. Otherwise records on the
/// file that Kimi skips it. `open` indicates whether the system directory itself meets the
/// requirements.
fn accepted(scan: &mut Discovery<'_>, file: usize, open: bool, owner: Option<u32>) -> bool {
    let path = &scan.catalog.paths[file];
    let safe = open && intact(path, owner) && path.parent().is_some_and(|dir| intact(dir, owner));
    if !safe {
        skipped(scan, file, State::Disabled, Reason::UnsafePermissions);
    }
    safe
}

/// Marks the file as unused by Kimi.
fn skipped(scan: &mut Discovery<'_>, file: usize, state: State, reason: Reason) {
    let kind = scan.catalog.files[file].kind;
    let fact = Fact::new(kind, &scan.catalog.entry_name(file), state, reason, None);
    scan.record(file, fact);
}

/// The system administrator's user ID, taken from the owner of the system root directory. It's 0 on
/// a real machine and the current user's ID in temporary test directories. Windows skips this
/// check.
#[cfg(unix)]
fn owner(system: &Path) -> Option<u32> {
    read_scope::metadata(system).ok().map(|stat| stat.st_uid)
}

/// Windows requires only that the path isn't a link.
#[cfg(windows)]
fn owner(_system: &Path) -> Option<u32> {
    None
}

/// Checks that the entry isn't a link, belongs to the expected owner and is writable only by that
/// owner.
#[cfg(unix)]
fn intact(path: &Path, owner: Option<u32>) -> bool {
    read_scope::entry(path).is_ok_and(|(stat, link)| {
        link.is_none() && Some(stat.st_uid) == owner && stat.st_mode & 0o022 == 0
    })
}

/// Checks that the entry isn't a link.
#[cfg(windows)]
fn intact(path: &Path, _owner: Option<u32>) -> bool {
    read_scope::entry(path).is_ok_and(|(_, link)| link.is_none())
}

/// Reads the policy and registers one row per restriction. If the format is invalid, Kimi refuses
/// to start and the reader ignores the restrictions.
fn restrictions(scan: &mut Discovery<'_>, file: usize) -> Policy {
    let Loaded::Used(doc) = toml::read(scan, file, &Shape::Any) else {
        return Policy::default();
    };
    let broken = policy::mismatch(&doc.data);
    super::rows::each(&super::texts::REQUIREMENTS, &doc.data, |path, value| {
        let (state, reason) = match &broken {
            Some(wrong) => super::rows::broken(path, wrong, &policy::POLICY, value),
            None => super::rows::status(&super::texts::REQUIREMENTS, path),
        };
        let mut fact = Fact::new(
            Category::Permissions,
            &path.join("."),
            state,
            reason,
            doc.at(path),
        );
        fact.documented = Some(path.iter().copied().map(str::to_owned).collect());
        scan.record(file, fact);
    });
    if broken.is_some() {
        return Policy::default();
    }
    Policy::new(file, doc.data)
}
