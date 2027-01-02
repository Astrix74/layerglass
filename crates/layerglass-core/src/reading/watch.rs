//! Watches directory trees, specific names in a tool's directory, and individual files read
//! elsewhere. Changes to unrelated files in the home folder, such as session records outside those
//! watches, don't trigger a reread. The app sets up watches from `Scan::watch_paths` and filters
//! system events with `change_matters`.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::fs::paths;

/// A file or directory to watch. Ordering and equality let `watch_paths` sort and deduplicate the
/// list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WatchPath {
    /// The path to watch. `Scan::watch_paths` returns the real path after resolving symbolic links.
    pub path: PathBuf,
    /// When an adapter grants access by directory, attaching the watch mustn't extend access
    /// through a replacement link. Used only during path resolution in `watch_paths`. Always
    /// `false` in the results.
    pub(super) pinned: bool,
    /// For a directory, changes at every depth count, including those below its immediate children.
    pub tree: bool,
    /// Filename patterns registered by the program. A leading `*` matches a suffix and a trailing
    /// one matches a prefix.
    pub only: Vec<&'static str>,
    /// Exact filenames read from configuration or Git registrations. Asterisks are literal parts of
    /// the names.
    pub(super) exact: Vec<OsString>,
}

impl WatchPath {
    /// Checks whether a filename is a registered child or matches a predefined pattern.
    fn includes(&self, name: &OsStr) -> bool {
        self.exact.iter().any(|exact| exact == name)
            || name
                .to_str()
                .is_some_and(|name| self.only.iter().any(|pattern| matches_name(pattern, name)))
    }
}

/// Checks whether the system event path `changed` matches an active watch in `watched`. A name
/// filter can exclude routine writes such as `history.jsonl` beside configuration files.
pub fn change_matters(watched: &[WatchPath], changed: &Path) -> bool {
    let name = changed.file_name().unwrap_or_default();
    // Ignore unrelated events on the same volume. Match registered paths, child names, and patterns
    // even under `.git`. Recursive watches skip `.git` to avoid routine Git activity.
    let git = changed.components().any(|c| c.as_os_str() == ".git");
    watched.iter().any(|w| {
        w.path == changed
            || (changed.parent() == Some(w.path.as_path()) && w.includes(name))
            || (w.tree && !git && changed.starts_with(&w.path))
    })
}

/// Matches exact filenames or prefixes and suffixes marked with an asterisk. Uses a fixed prefix to
/// detect when a Git shared index reappears.
fn matches_name(pattern: &str, name: &str) -> bool {
    if let Some(ending) = pattern.strip_prefix('*') {
        name.ends_with(ending)
    } else if let Some(start) = pattern.strip_suffix('*') {
        name.starts_with(start)
    } else {
        pattern == name
    }
}

/// Resolves watch requests to existing real paths, adds files outside the coverage of directory
/// watches, then sorts and deduplicates the results.
pub(crate) fn watch_paths<'a>(
    wanted: &[WatchPath],
    files: impl Iterator<Item = (&'a Path, Option<&'a Path>)>,
) -> Vec<WatchPath> {
    let _remembering = crate::fs::disk::Remembering::start();
    let mut out: Vec<WatchPath> = wanted
        .iter()
        .filter(|w| paths::real_dir(&w.path).is_some() || paths::real_file(&w.path).is_some())
        .filter_map(|w| {
            let path = paths::follow(&w.path)?;
            if w.pinned && path != w.path {
                return None;
            }
            // `pinned` matters only during resolution. If the same file is also registered as a
            // source, leaving this flag in the result makes the surviving entry unpredictable after
            // deduplication. The watcher would mistake that for a scope change and repeatedly
            // register watches and reread files.
            Some(WatchPath {
                path,
                pinned: false,
                ..w.clone()
            })
        })
        .collect();
    // Check only ancestors for recursive coverage so each file doesn't require a scan of every
    // watch collected so far.
    let trees: HashSet<_> = out
        .iter()
        .filter(|w| w.tree)
        .map(|w| w.path.clone())
        .collect();
    out.extend(
        files
            // Skip separate registration for verified files without aliases inside recursively
            // watched trees. Still resolve the real targets of symbolic links and uncertain
            // sources.
            .filter_map(|(path, verified)| {
                if verified == Some(path) && path.ancestors().any(|p| trees.contains(p)) {
                    None
                } else {
                    paths::real_file(path)
                }
            })
            .filter(|path| !path.ancestors().any(|p| trees.contains(p)))
            .map(|path| WatchPath {
                path,
                pinned: false,
                tree: false,
                only: Vec::new(),
                exact: Vec::new(),
            }),
    );
    // The system registers each path once. Combine the names requested by different readers so the
    // remaining names still receive events if one disappears.
    out.sort_unstable_by(|a, b| (&a.path, a.tree).cmp(&(&b.path, b.tree)));
    out.dedup_by(|next, kept| {
        if kept.path != next.path {
            return false;
        }
        kept.tree |= next.tree;
        kept.only.append(&mut next.only);
        kept.exact.append(&mut next.exact);
        true
    });
    for entry in &mut out {
        entry.only.sort_unstable();
        entry.only.dedup();
        entry.exact.sort_unstable();
        entry.exact.dedup();
    }
    out
}

#[cfg(test)]
#[path = "../../tests/unit/reading/watch.rs"]
mod tests;
