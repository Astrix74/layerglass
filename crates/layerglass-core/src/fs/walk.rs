//! Lists configuration files in a directory at the requested levels. `reading/listing.rs` records
//! unconfirmed directories in the report. Auxiliary lookups can take just the matches.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::model::ReferenceProblem;
use crate::{fs::disk, fs::paths};

/// The directory layout specified by a configuration kind. Layerglass imposes no file count or
/// depth limit of its own on recursive discovery.
pub(crate) enum Selection<'a> {
    /// Recursively finds files with a given extension.
    Recursive(&'a str),
    /// Recursively finds files with a given extension, including files and subdirectories whose
    /// names start with a dot.
    RecursiveWithHidden(&'a str),
    /// Configuration files directly in this directory.
    Files(&'a str),
    /// Immediate subdirectories, such as skill entry points.
    Folders,
}

/// Returns results along with sources that couldn't be checked. An optional root that's absent as
/// expected produces no diagnostic.
pub(crate) fn discover(
    dir: &Path,
    mode: Selection<'_>,
    mut failed: impl FnMut(&Path),
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_owned()];
    let mut seen = HashSet::new();
    while let Some(folder) = pending.pop() {
        let real = match paths::reference_dir(&folder) {
            Ok(real) => real,
            Err((ReferenceProblem::Missing, _)) if folder == dir => continue,
            Err(_) => {
                failed(&folder);
                continue;
            }
        };
        if !seen.insert(real.clone()) {
            continue;
        }
        let Ok(entries) = disk::read_dir(&real) else {
            failed(&folder);
            continue;
        };
        let mut names = Vec::new();
        for name in entries {
            match name {
                Ok(name)
                    if matches!(mode, Selection::RecursiveWithHidden(_))
                        || !name.to_string_lossy().starts_with('.') =>
                {
                    names.push(name)
                }
                Ok(_) => {}
                Err(_) => failed(&folder),
            }
        }
        names.sort_unstable();
        // Retain the parent only while classifying entries at this level. Verify it again at the
        // next level and when reading actual content.
        let mut siblings = crate::fs::read_scope::Entries::default();
        for name in names.into_iter().rev() {
            let path = folder.join(name);
            let matches_file = match mode {
                Selection::Files(ext)
                | Selection::Recursive(ext)
                | Selection::RecursiveWithHidden(ext) => path.extension().is_some_and(|e| e == ext),
                Selection::Folders => false,
            };
            if !matches!(mode, Selection::Files(_)) {
                match paths::reference(&path, disk::Seen::Dir, &mut siblings) {
                    Ok(_) => {
                        if matches!(mode, Selection::Folders) {
                            found.push(path)
                        } else {
                            pending.push(path)
                        }
                        continue;
                    }
                    Err((ReferenceProblem::WrongType, _)) => {}
                    Err(_) => {
                        failed(&path);
                        continue;
                    }
                }
            }
            if matches_file {
                match paths::reference(&path, disk::Seen::File, &mut siblings) {
                    Ok(_) => found.push(path),
                    Err((ReferenceProblem::WrongType, _)) => {}
                    Err(_) => failed(&path),
                }
            }
        }
    }
    found.sort();
    found
}

/// Lists files at one level for session evidence and auxiliary lookups. Failures here don't count
/// as configuration errors.
pub(crate) fn files_in(dir: &Path, ext: &str) -> Vec<PathBuf> {
    discover(dir, Selection::Files(ext), |_| {})
}

/// Finds immediate subdirectories for auxiliary lookups, skipping names that start with a dot.
pub(crate) fn folders_in(dir: &Path) -> Vec<PathBuf> {
    discover(dir, Selection::Folders, |_| {})
}
