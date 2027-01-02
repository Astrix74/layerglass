//! Codex uses the main checkout root to select a trust record. The reader verifies linked worktrees
//! through Git's two-way registration and reads only a bounded amount of local metadata. See
//! <https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/git-utils/src/trust.rs>.

use super::{Repo, metadata};
use crate::fs::paths::Roots;
use crate::{fs::disk, fs::paths};
use std::path::{Path, PathBuf};

/// Codex's read limit for a single Git pointer file.
const METADATA_BYTES: usize = 64 * 1024;

/// Searches upward for the nearest Git repository, skipping `.git` directories unless `HEAD`
/// resolves to a file or directory. Returns the worktree and verified main checkout. Incomplete
/// registration prevents inheriting the main checkout's decision. Records metadata paths in
/// `watched` for rescans, skipping ancestor markers above the home folder.
pub(crate) fn codex_checkout(
    roots: &Roots,
    dir: &Path,
    mut watched: impl FnMut(PathBuf),
) -> Option<Repo> {
    for folder in roots.ancestors(dir) {
        let marker = folder.join(".git");
        let watch_ancestor = folder == roots.home || !roots.home.starts_with(&folder);
        if watch_ancestor {
            watched(marker.clone());
        }
        if paths::real_dir(&marker).is_some() {
            let head = marker.join("HEAD");
            if watch_ancestor {
                watched(head.clone());
            }
            if paths::real_file(&head).is_some() || paths::real_dir(&head).is_some() {
                return Some(Repo {
                    main: folder.clone(),
                    root: folder,
                });
            }
        } else if paths::real_file(&marker).is_some() {
            let main = worktree_main(roots, &folder, &marker, &mut watched)?;
            return Some(Repo { root: folder, main });
        }
    }
    None
}

/// Verifies the private Git directory's registration of the current worktree, shared directory, and
/// main checkout. Returns the original spelling of the main checkout path.
fn worktree_main(
    roots: &Roots,
    folder: &Path,
    marker: &Path,
    watched: &mut impl FnMut(PathBuf),
) -> Option<PathBuf> {
    let declared = pointer(roots, marker, b"gitdir:", watched)?;
    watched(declared.clone());
    if disk::is_link(&declared) {
        return None;
    }
    let private = paths::real_dir(&declared)?;
    let worktrees = private
        .parent()
        .filter(|dir| dir.file_name().is_some_and(|name| name == "worktrees"))?;
    let common = worktrees.parent()?;
    let back = pointer(roots, &private.join("gitdir"), b"", watched)?;
    let linked_common = pointer(roots, &private.join("commondir"), b"", watched)?;
    if back.file_name()? != ".git"
        || paths::real_dir(back.parent()?)? != paths::real_dir(folder)?
        || paths::real_dir(&linked_common)? != common
    {
        return None;
    }
    let main = declared.parent()?.parent()?.parent()?;
    let main_marker = main.join(".git");
    watched(main_marker.clone());
    let main_git = paths::real_dir(&main_marker)
        .or_else(|| paths::real_dir(&pointer(roots, &main_marker, b"gitdir:", watched)?))?;
    (main_git == common).then(|| main.to_path_buf())
}

/// Reads a local Git path with an optional gitdir: prefix. Symbolic links and out-of-scope,
/// oversized, or empty registrations can't grant trust.
fn pointer(
    roots: &Roots,
    file: &Path,
    prefix: &[u8],
    watched: &mut impl FnMut(PathBuf),
) -> Option<PathBuf> {
    roots.ancestors(&paths::normalize(file)).next()?;
    watched(file.to_path_buf());
    if disk::is_link(file) {
        return None;
    }
    let bytes = metadata::read(roots, file, METADATA_BYTES).ok()??;
    let name = bytes.trim_ascii().strip_prefix(prefix)?.trim_ascii();
    #[cfg(unix)]
    let name = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(name);
    #[cfg(not(unix))]
    let name = std::ffi::OsStr::new(std::str::from_utf8(name).ok()?);
    let target = paths::normalize(&file.parent()?.join(name));
    (!name.is_empty() && roots.ancestors(&target).next().is_some()).then_some(target)
}
