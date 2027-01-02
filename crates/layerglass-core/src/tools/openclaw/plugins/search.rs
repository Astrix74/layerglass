//! Searches the configuration directory, workspaces, and explicitly configured directories for
//! potential plugins and registers their manifests. The caller determines which directories are
//! plugins and which manifests to use.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/plugins/discovery.ts>
use super::format::{Format, Kind, NATIVE, detect};
use super::note;
use super::policy::Place;
use crate::fs::{disk, paths};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, TreeRules};
use crate::tools::openclaw::folders;
use crate::tools::openclaw::includes::Config;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

const SKIPPED: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".turbo",
    ".yarn",
    ".yarn-cache",
    "build",
    "coverage",
    "dist",
    "node_modules",
];

/// A directory that may contain a plugin.
pub(super) struct Folder {
    pub path: PathBuf,
    pub place: Place,
    /// The source scope inherited by the plugin's contents.
    pub scope: Scope,
    /// Applies only to agents in this workspace.
    pub workspace: Option<usize>,
    /// Manifests registered in the directory.
    pub manifests: Vec<usize>,
}

/// All plugin directories found.
#[derive(Default)]
pub(in super::super) struct Plugins {
    pub(super) folders: Vec<Folder>,
}

impl Plugins {
    /// Plugins in the configuration directory.
    pub(in super::super) fn shared(&mut self, scan: &mut Discovery<'_>) {
        self.collect(scan, "extensions", Place::Shared, None);
    }

    /// Plugins in the current workspace. `n` is the workspace ID in the agent roster.
    pub(in super::super) fn workspace(&mut self, scan: &mut Discovery<'_>, n: usize) {
        self.collect(scan, ".openclaw/extensions", Place::Workspace, Some(n));
    }

    /// Expands `plugins.load.paths`.
    pub(in super::super) fn extra(
        &mut self,
        scan: &mut Discovery<'_>,
        config: &Config,
        state: &Path,
    ) {
        let path = ["plugins", "load", "paths"];
        folders::each(scan, config, &path, state, |scan, _, dir| {
            scan.layer(Scope::Configured, dir);
            self.collect(scan, "", Place::Configured, None);
        });
    }

    /// Registers manifests and plugin directories from one source. If an explicitly configured
    /// directory is itself a plugin, its subdirectories no longer count as plugins.
    fn collect(
        &mut self,
        scan: &mut Discovery<'_>,
        dir: &str,
        place: Place,
        workspace: Option<usize>,
    ) {
        let root = scan.root.join(dir);
        let first = scan.catalog.files.len();
        let rules = TreeRules {
            max_depth: Some(2),
            skip: SKIPPED,
            accepts: |path, depth| holder(path).is_some_and(|(_, inner)| depth <= 1 + inner),
            ..TreeRules::new(&[NATIVE, "plugin.json"])
        };
        scan.tree(dir, Category::Plugins, rules);
        let mut found: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
        // Unreadable directories already have their own rows. Skip their contents.
        let mut blocked: HashSet<PathBuf> = HashSet::new();
        for file in first..scan.catalog.files.len() {
            let path = scan.catalog.paths[file].clone();
            match holder(&path).filter(|_| manifest(&path)) {
                Some((folder, _)) => found.entry(folder.into()).or_default().push(file),
                None => {
                    scan.incomplete_source(file);
                    blocked.insert(path);
                }
            }
        }
        if blocked.contains(&root) {
            return;
        }
        let own = found.remove(&root).unwrap_or_default();
        let single = place == Place::Configured && detect(scan, &root, &own) != Kind::Nothing;
        let unused: Vec<usize> = if single {
            let inner = std::mem::take(&mut found);
            found.insert(root, own);
            inner.into_values().flatten().collect()
        } else {
            for folder in subfolders(&root) {
                if !blocked.contains(&folder) {
                    found.entry(folder).or_default();
                }
            }
            own
        };
        for file in unused {
            note(scan, file, State::Disabled, Reason::NotRead, None);
        }
        let scope = scan.scope;
        let folders = found.into_iter().map(|(path, manifests)| Folder {
            path,
            place,
            scope,
            workspace,
            manifests,
        });
        self.folders.extend(folders);
    }
}

/// Source subdirectories to search for bundles without manifests. Excludes backups, disabled
/// directories, and directories outside the search.
fn subfolders(root: &Path) -> Vec<PathBuf> {
    let Some(real) = paths::real_dir(root) else {
        return Vec::new();
    };
    let names = disk::read_dir(&real).into_iter().flatten().flatten();
    names
        .map(|name| root.join(name))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            !SKIPPED.contains(&name.to_lowercase().as_str())
                && !retired(&name)
                && paths::real_dir(path).is_some()
        })
        .collect()
}

/// Checks whether the filename identifies a manifest.
fn manifest(path: &Path) -> bool {
    path.ends_with(NATIVE) || path.ends_with(Format::Agent.manifest())
}

/// Checks whether the manifest requires strict JSON.
pub(in super::super) fn strict(path: &Path) -> bool {
    path.ends_with(Format::Agent.manifest()) && holder(path).is_some_and(|(_, inner)| inner == 0)
}

/// Returns the plugin directory containing the manifest and the manifest's depth below it. Backup
/// and disabled directories don't count as plugins.
pub(super) fn holder(path: &Path) -> Option<(&Path, usize)> {
    let parent = path.parent()?;
    let name = parent.file_name()?.to_str()?;
    let (folder, inner) = match name {
        ".codex-plugin" | ".cursor-plugin" | ".claude-plugin" => (parent.parent()?, 1),
        _ => (parent, 0),
    };
    let name = folder.file_name()?.to_str()?;
    (!retired(name)).then_some((folder, inner))
}

/// Checks whether the name marks a backup or disabled directory.
fn retired(name: &str) -> bool {
    let name = name.to_lowercase();
    name.ends_with(".bak") || name.contains(".backup-") || name.contains(".disabled")
}
