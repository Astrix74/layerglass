//! File rules select ancestors within repository boundaries and set the authorized scope and root
//! directory for each group of sources.
use super::Discovery;
use crate::model::declaration::Scope;
use std::path::{Path, PathBuf};

/// Inherits parent configuration only within known version control boundaries. Falls back to the
/// selected directory itself if there's no repository marker.
pub(crate) fn repository(roots: &crate::Roots, project: &Path, allow_jj: bool) -> PathBuf {
    enclosing_repository(roots, project, allow_jj).unwrap_or_else(|| project.to_path_buf())
}

/// Finds the nearest repository marker among the first 32 directories starting at `project` and
/// walking upward. Also recognizes Jujutsu repositories when `allow_jj` is set.
pub(crate) fn enclosing_repository(
    roots: &crate::Roots,
    project: &Path,
    allow_jj: bool,
) -> Option<PathBuf> {
    roots.ancestors(project).take(32).find(|p| {
        let git = p.join(".git");
        crate::fs::paths::real_dir(&git).is_some()
            || crate::fs::paths::real_file(&git).is_some()
            || (allow_jj && crate::fs::paths::real_dir(&p.join(".jj")).is_some())
    })
}

/// Returns the folder name or the entire path for a folder with no name, such as `/`.
pub(crate) fn project_name(dir: &Path) -> String {
    crate::redact::mask(&dir.file_name().map_or_else(
        || dir.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    ))
}

impl Discovery<'_> {
    /// Switches to this tool's next layer. The path must come from fixed rules or the current
    /// project grant.
    pub(crate) fn layer(&mut self, scope: Scope, root: PathBuf) {
        self.scope = scope;
        self.root = root;
    }
}
