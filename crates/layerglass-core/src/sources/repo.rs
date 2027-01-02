//! Finds the Git repository containing a folder by inspecting only `.git` on disk, without running
//! git. Project readers use it to locate the repository root and main checkout. Claude Code
//! resolves local project settings and automatic memory from the repository root. Readers look for
//! project skills, subagents, and similar items from the project folder up to that root. See
//! `docs/tools/` for the levels each tool reads.

use std::path::{Path, PathBuf};

use crate::fs::paths::{self, Roots};
use crate::sources::text;

/// Verifies the main checkout and registered worktrees when Codex selects a trust record.
mod codex_trust;
pub(crate) use codex_trust::codex_checkout;

/// Parses regular and split indexes in memory.
mod index;
/// Bounded reads of Git metadata and repository configuration.
mod metadata;
/// A tracking status cache shared within each scan.
mod tracking;

pub(crate) use tracking::TrackingCache;

/// The repository containing a folder.
pub(crate) struct Repo {
    /// The directory containing `.git`, which is the repository root.
    pub root: PathBuf,
    /// The root of the main checkout. Normally this is `root`. If `root` is a linked worktree, this
    /// is the root of its main checkout.
    pub main: PathBuf,
}

/// For worktrees and submodules, `.git` is a file that starts with this prefix followed by the
/// location of the real Git directory.
const GIT_FILE_PREFIX: &str = "gitdir:";
/// A linked worktree's `.git` file points here inside the main checkout (`<main
/// checkout>/.git/worktrees/<name>`). The path before this segment is the main checkout's root. A
/// submodule points to `.git/modules` and counts as a separate repository rather than a worktree.
const WORKTREES: &str = "/.git/worktrees/";

/// Checks whether the folder is a repository root by looking for a `.git` directory or file (linked
/// worktrees and submodules). Follows symbolic links without accessing network locations.
pub(crate) fn is_root(folder: &Path) -> bool {
    let git = folder.join(".git");
    paths::real_dir(&git).is_some() || paths::real_file(&git).is_some()
}

/// Finds the repository containing `dir` by searching upward from the directory itself for the
/// nearest repository root. Returns `None` if none is found within the search boundary set by
/// `roots`.
pub(crate) fn of(roots: &Roots, dir: &Path) -> Option<Repo> {
    let root = roots.ancestors(dir).find(|folder| is_root(folder))?;
    Some(Repo {
        main: main_checkout(&root).unwrap_or_else(|| root.clone()),
        root,
    })
}

/// Reads the main checkout root for a linked worktree from its `.git` file. Returns `None` if
/// `.git` isn't a file, doesn't point to a worktree (as with submodules), or can't be read.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    // If `.git` is a directory, return `None` here. An ordinary repository is its own main
    // checkout.
    paths::real_file(&git)?;
    let read = text::read(&git);
    let target = read.text.trim().strip_prefix(GIT_FILE_PREFIX)?.trim();
    // The path can be relative, as written by `git worktree add --relative-paths`. Since `join`
    // uses absolute paths directly, both forms work.
    let target = paths::normalize(&root.join(target));
    // The portion before `/.git/worktrees/` is the main checkout root. Submodule paths lack this
    // segment, yielding `None`.
    let (main, _) = target.to_str()?.split_once(WORKTREES)?;
    Some(PathBuf::from(main))
}

/// Outside a repository, returns just the given folder. Inside one, lists directories up to the
/// repository root, nearest first, stopping before the home folder because its `.claude` directory
/// is the setup itself. Searches for project skills, subagents, output styles, dynamic workflows,
/// and Codex skills follow this order.
pub(crate) fn folders_up(roots: &Roots, dir: &Path) -> Vec<PathBuf> {
    let Some(repo) = of(roots, dir) else {
        return vec![dir.to_path_buf()];
    };
    // Walk upward until we pass the repository root or reach the home folder.
    roots
        .ancestors(dir)
        .take_while(|folder| folder.starts_with(&repo.root) && *folder != roots.home)
        .collect()
}
