//! Tracks directories reached through symbolic links on the way to registered files, for example
//! when all of `~/.claude/skills` points to another folder. The interface shows the real location
//! beside the directory heading.
//!
//! `registration.rs` calls `note` when registering files. At the end of the scan, `builder.rs`
//! calls `into_list` to put the results in the report. `FileMeta.link_to` records links on files
//! themselves. Only directories are considered here.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::model::FolderLink;

/// Directory links collected during the scan.
#[derive(Default)]
pub(super) struct FolderLinks {
    /// Directories already checked. Their ancestors have also been checked, so another visit can
    /// stop here.
    seen: HashSet<PathBuf>,
    /// Maps each display path to the display path of its real location.
    found: BTreeMap<String, String>,
}

impl FolderLinks {
    /// Walks up from the directory containing `path` to the home folder or filesystem root,
    /// recording each level whose real location differs.
    pub(super) fn note(&mut self, path: &Path, roots: &Roots) {
        for folder in path.ancestors().skip(1) {
            if folder == roots.home
                || folder == roots.system
                || folder.parent().is_none()
                || !self.seen.insert(folder.to_path_buf())
            {
                break;
            }
            if let Some(real) = paths::real_dir(folder)
                && !same_place(folder, &real, roots)
            {
                self.found
                    .insert(roots.display(folder), roots.display(&real));
            }
        }
    }

    /// Returns the results sorted by path.
    pub(super) fn into_list(self) -> Vec<FolderLink> {
        self.found
            .into_iter()
            .map(|(path, target)| FolderLink { path, target })
            .collect()
    }
}

/// Checks whether `real` refers to `folder` itself. Ignores links through the home folder or
/// filesystem root itself and the way macOS places `/etc`, `/tmp`, and `/var` under `/private`.
fn same_place(folder: &Path, real: &Path, roots: &Roots) -> bool {
    let from_root = |root: &Path| {
        let rest = folder.strip_prefix(root).ok()?;
        Some(paths::real_dir(root)?.join(rest) == real)
    };
    from_root(&roots.home)
        .or_else(|| from_root(&roots.system))
        .unwrap_or(folder == real)
        || real
            .strip_prefix("/private")
            .is_ok_and(|rest| folder.strip_prefix("/") == Ok(rest))
}
