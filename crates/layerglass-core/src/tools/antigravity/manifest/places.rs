//! Resolves manifest paths, checks read access, and determines whether each location contains an
//! item. See <https://antigravity.google/docs/customization-discovery/>.
use super::super::layers::{FOLDERS, Project};
use super::super::sources::{AGENT, Manifest, PLUGIN, SKILL, version};
use super::Walk;
use crate::fs::{disk, paths};
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{
    Discovery,
    references::{Watch, permitted},
};
use std::path::{Path, PathBuf};

/// Hidden directories that manifest paths can cross. All are known configuration directories.
const HIDDEN: &[&str] = &[
    ".agent", ".agents", ".claude", ".codex", ".config", ".gemini",
];

/// The status and reason when an item can't be used.
pub(super) type Refusal = (State, Reason);

/// Relative paths in the manifest's `path` field start at the parent of the configuration
/// directory. Project manifests also use the repository root as a base.
pub(super) fn bases(path: &Path, project: Option<&Project>) -> Vec<PathBuf> {
    let folder = path.parent().unwrap_or(path);
    let holder = match folder.file_name().and_then(|name| name.to_str()) {
        Some(name) if FOLDERS.contains(&name) => folder.parent().unwrap_or(folder),
        _ => folder,
    };
    let root = project.filter(|project| path.starts_with(&project.root));
    let root = root.map(|project| project.root.clone());
    std::iter::once(holder.to_path_buf()).chain(root).collect()
}

impl Walk<'_> {
    /// Resolves the path and determines its authorized scope. For relative paths in project
    /// manifests, tries the parent of `.agents` first and falls back to the repository root if the
    /// target doesn't exist there.
    pub(super) fn locate(
        &self,
        scan: &mut Discovery<'_>,
        manifest: &Manifest,
        written: &str,
    ) -> Result<(PathBuf, Scope, PathBuf), Refusal> {
        const UNREAD: Refusal = (State::Unconfirmed, Reason::IncompleteSource);
        let absolute =
            written == "~" || written.starts_with("~/") || Path::new(written).is_absolute();
        let home = scan.roots.home.clone();
        let candidates: Vec<PathBuf> = if absolute {
            vec![scan.roots.resolve(written, &home)]
        } else {
            manifest
                .bases
                .iter()
                .map(|base| scan.roots.resolve(written, base))
                .collect()
        };
        let present = |path: &&PathBuf| !paths::missing(path);
        let path = candidates
            .iter()
            .find(present)
            .or(candidates.first())
            .ok_or(UNREAD)?
            .clone();
        let inside = self
            .project
            .filter(|project| path.starts_with(&project.root));
        let (scope, base) = match inside {
            _ if let Some(owner) = self.owner
                && path.starts_with(owner.folder) =>
            {
                (owner.scope, owner.folder.to_path_buf())
            }
            Some(project) if path.starts_with(&project.current) => {
                (Scope::Project, project.current.clone())
            }
            Some(project) => (Scope::Parent, project.root.clone()),
            // The CLI restricts skills and plugins in project manifests to the repository, while
            // official examples allow absolute paths.
            None if self.origin.in_project()
                && matches!(self.kind, Category::Skills | Category::Plugins) =>
            {
                return Err((State::Unconfirmed, Reason::OutsideScope));
            }
            None => (Scope::Configured, home.clone()),
        };
        // Never expand the entire home folder.
        if home.starts_with(&path) {
            return Err((State::Unconfirmed, Reason::OutsideScope));
        }
        if paths::missing(&path) {
            if !permitted(&path, &base, HIDDEN) {
                return Err((State::Unconfirmed, Reason::OutsideScope));
            }
            scan.watch_dynamic(&path, &base, Watch::File);
            return Err(UNREAD);
        }
        // Check an individual file against its containing directory.
        let folder = match paths::real_dir(&path) {
            Some(_) => path.as_path(),
            None => path.parent().unwrap_or(&path),
        };
        if folder != base {
            scan.declared_folder(folder, &[(scope, &base)], HIDDEN)
                .map_err(|reason| (State::Unconfirmed, reason))?;
        }
        Ok((path, scope, base))
    }
}

/// Returns the entry file if the location itself represents one item. The `packages` flag allows
/// skills to be versioned packages.
pub(super) fn item(kind: Category, path: &Path, packages: bool) -> Option<PathBuf> {
    let file = |path: PathBuf| paths::real_file(&path).is_some().then_some(path);
    let markdown = path.extension().is_some_and(|ext| ext == "md");
    match kind {
        Category::Skills if path.ends_with(SKILL) => file(path.to_path_buf()),
        Category::Skills if packages => file(path.join(SKILL)).or_else(|| packaged(path)),
        Category::Skills => file(path.join(SKILL)),
        Category::Agents if markdown => file(path.to_path_buf()),
        Category::Agents => file(path.join(AGENT)),
        Category::Plugins => PLUGIN.iter().find_map(|name| file(path.join(name))),
        _ if markdown => file(path.to_path_buf()),
        _ => None,
    }
}

/// The selected version of a packaged skill.
fn packaged(path: &Path) -> Option<PathBuf> {
    let versions = disk::read_dir(path).ok()?.flatten().filter_map(|name| {
        let dir = path.join(name);
        Some((version(&dir)?, dir.join(SKILL)))
    });
    versions
        .filter(|(_, file)| paths::real_file(file).is_some())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, file)| file)
}
