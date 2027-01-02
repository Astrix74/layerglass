//! Locates global npm packages and reads their versions from manifests. Checks directories, mise
//! configuration, and nvm aliases without running Node, npm, or a version manager.
//!
//! `scan/installations.rs` looks for each tool's package in these directories to identify
//! selectable clients. Without evidence of a client, the `version.rs` files in `tools/claude` and
//! `tools/codex` call `version` to look up the package version.
//!
//! Each Node version has its own global packages. When several versions are installed, mise and nvm
//! each record their default. That version comes first, followed by the rest from newest to oldest.
//! Neither project files such as `.nvmrc` and `mise.toml` nor temporary version changes in a
//! terminal affect this order.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use super::versions::{HOMEBREW, VersionKey, version_key};
use crate::format::json::{Json, Node};
use crate::format::toml;
use crate::fs::paths::{self, Roots};
use crate::sources::text;

/// An nvm alias can point to another alias. This depth limit prevents cycles from running forever.
const ALIAS_LIMIT: usize = 8;

/// Lists global package directories in search order. Homebrew's Node comes first, followed by
/// `~/.npm-global`, Bun (`install.globalDir` in <https://bun.sh/docs/runtime/bunfig>), pnpm
/// (<https://pnpm.io/global-packages>), and finally the Node versions installed by mise and nvm.
pub(crate) fn folders(roots: &Roots) -> Vec<PathBuf> {
    let home = &roots.home;
    let mut found: Vec<PathBuf> = HOMEBREW
        .iter()
        .map(|prefix| roots.system_path(&format!("{prefix}/lib/node_modules")))
        .chain([
            home.join(".npm-global/lib/node_modules"),
            home.join(".bun/install/global/node_modules"),
        ])
        .collect();
    // pnpm creates a directory named after a hash for each installation.
    let mut installs = subfolders(&home.join("Library/pnpm/global/v11"));
    installs.sort();
    found.extend(installs.iter().map(|folder| folder.join("node_modules")));
    let mise = home.join(".local/share/mise/installs/node");
    let nvm = home.join(".nvm/versions/node");
    for (folder, active) in [
        (&mise, mise_node(home, &mise)),
        (&nvm, nvm_node(&home.join(".nvm/alias"), &nvm)),
    ] {
        let mut nodes = subfolders(folder);
        nodes.sort_by_cached_key(|node| (active.as_ref() != Some(node), Reverse(node_key(node))));
        found.extend(nodes.iter().map(|node| node.join("lib/node_modules")));
    }
    found
}

/// Searches for `package` (for example, `@openai/codex`) in [`folders`] order. Stops at the first
/// readable manifest object, even if it has no version.
pub(crate) fn version(roots: &Roots, package: &str) -> Option<String> {
    folders(roots)
        .iter()
        .find_map(|folder| Manifest::read(&folder.join(package)))
        .and_then(|manifest| manifest.version)
}

/// The two fields needed from a package's `package.json`, both at the top level.
pub(crate) struct Manifest {
    pub name: Option<String>,
    pub version: Option<String>,
}

impl Manifest {
    /// Reads the manifest in a package directory. Returns `None` if it's missing, unreadable, or
    /// not an object.
    pub(crate) fn read(package: &Path) -> Option<Self> {
        Self::read_file(&package.join("package.json"))
    }

    /// Reads a manifest that specifies a name and version in the same format as `package.json`.
    pub(crate) fn read_file(path: &Path) -> Option<Self> {
        let read = text::read(path);
        let doc: serde_json::Value = serde_json::from_str(&read.text).ok()?;
        let field = |name: &str| doc.as_object()?.get(name)?.as_str().map(str::to_owned);
        doc.is_object().then(|| Self {
            name: field("name"),
            version: field("version"),
        })
    }
}

/// Lists actual subdirectories. Skips links such as `22` and `latest` that version managers create
/// for sibling directories so each directory appears once.
fn subfolders(folder: &Path) -> Vec<PathBuf> {
    // Resolve symbolic links and confirm the location is local before listing subdirectories. Never
    // query a network location, even once (docs/security-model.md).
    let Some(real) = paths::real_dir(folder) else {
        return Vec::new();
    };
    crate::fs::disk::read_dir(&real)
        .into_iter()
        .flatten()
        .flatten()
        .map(|name| real.join(name))
        .filter(|child| paths::real_dir(child).is_some_and(|target| target == *child))
        .collect()
}

/// Sorts Node directories by the version in the directory name, allowing nvm's `v` prefix. Breaks
/// ties by name so enumeration order doesn't affect the result.
fn node_key(folder: &Path) -> (VersionKey, String) {
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    (version_key(name.trim_start_matches('v')), name)
}

/// Finds the default Node version for mise. The `node` entry under `[tools]` in
/// `~/.config/mise/config.toml` can be a string, a list whose first item is used, or a table with
/// `version` (<https://mise.jdx.dev/configuration.html>). Prefers the links mise creates for
/// version prefixes and aliases, such as `installs/node/22`
/// (<https://mise.jdx.dev/directories.html>).
fn mise_node(home: &Path, installs: &Path) -> Option<PathBuf> {
    let read = text::read(&home.join(".config/mise/config.toml"));
    let config = toml::parse(&read.text).ok()?;
    let wanted = config.get("tools")?.get("node")?;
    let wanted = first(wanted);
    let wanted = wanted.get("version").unwrap_or(wanted).as_str()?;
    if Path::new(wanted).components().count() != 1 {
        return None;
    }
    paths::real_dir(&installs.join(wanted)).or_else(|| newest_matching(installs, wanted))
}

/// Returns the first list item or the value itself if it isn't a list.
fn first(node: &Node) -> &Node {
    match &node.value {
        Json::Array(items) => items.first().unwrap_or(node),
        _ => node,
    }
}

/// Finds the Node version nvm uses in new terminals. The file `~/.nvm/alias/default` can contain a
/// version, a version prefix, `node`, or another alias
/// (<https://github.com/nvm-sh/nvm#set-default-node-version>). A value of `system` means no nvm
/// installation is used.
fn nvm_node(aliases: &Path, installs: &Path) -> Option<PathBuf> {
    let mut wanted = "default".to_owned();
    for _ in 0..ALIAS_LIMIT {
        let inside = Path::new(&wanted)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)));
        let alias = aliases.join(&wanted);
        if !inside || paths::real_file(&alias).is_none() {
            break;
        }
        text::read(&alias).text.trim().clone_into(&mut wanted);
    }
    match wanted.as_str() {
        "default" | "system" | "" => None,
        "node" | "stable" => newest_matching(installs, ""),
        version => newest_matching(installs, version.trim_start_matches('v')),
    }
}

/// Returns the newest directory whose version matches `wanted` exactly or starts with its version
/// components. If `wanted` is empty, picks the newest of all directories.
fn newest_matching(installs: &Path, wanted: &str) -> Option<PathBuf> {
    subfolders(installs)
        .into_iter()
        .filter(|folder| {
            let (_, name) = node_key(folder);
            name.trim_start_matches('v')
                .strip_prefix(wanted)
                .is_some_and(|rest| wanted.is_empty() || rest.is_empty() || rest.starts_with('.'))
        })
        .max_by_key(|folder| node_key(folder))
}
