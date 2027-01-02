//! Tracks files checked, file prefixes read, and directories listed during a scan. Each project
//! revisits the user's configuration directory. Sharing these results keeps disk lookups to one per
//! item and gives every project the same version.
//!
//! Each scan starts empty. Only disk observations are shared. Each registration checks read access
//! within its own scope. Reading the body and opening files after the scan both recheck the disk
//! without using these results.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::{ENTRY_LIMIT, Registered, single_link, text};
use crate::fs::{disk, paths, read_scope::FileType};
use crate::model::ReferenceProblem;

/// Directory entry names. An unreadable entry is `None`.
pub(super) type Names = Rc<[Option<OsString>]>;

/// A file that has been checked.
struct SeenFile {
    stamp: text::FileStamp,
    /// The beginning of the file, available only after a read. It matches the version in `stamp`.
    head: Option<Rc<[u8]>>,
}

/// Records successful lookups by path. Failed lookups are retried next time.
#[derive(Default)]
pub(crate) struct Observed {
    files: HashMap<PathBuf, SeenFile>,
    /// Maps each entry path to its real directory and the names it contains.
    folders: HashMap<PathBuf, (PathBuf, Names)>,
}

impl Observed {
    /// Checks the regular file at `path` and returns its version only if the verified location
    /// matches `real`, the path the caller just resolved.
    pub(super) fn file(
        &mut self,
        path: &Path,
        real: &Path,
    ) -> Result<text::FileStamp, ReferenceProblem> {
        if let Some(seen) = self.files.get(path)
            && seen.stamp.real == real
        {
            return Ok(seen.stamp.clone());
        }
        let stamp = text::stamp(path)
            .filter(|stamp| stamp.real == real)
            .ok_or(ReferenceProblem::Unavailable)?;
        single_link(&stamp)?;
        let seen = SeenFile {
            stamp: stamp.clone(),
            head: None,
        };
        self.files.insert(path.to_owned(), seen);
        Ok(stamp)
    }

    /// Returns the previously read beginning of the file only if its version matches the current
    /// registration.
    pub(super) fn head(&self, file: &Registered) -> Option<Rc<[u8]>> {
        self.files
            .get(&file.path)
            .filter(|seen| seen.stamp == file.stamp)?
            .head
            .clone()
    }

    /// Saves the beginning of the file just read.
    pub(super) fn keep_head(&mut self, file: &Registered, head: &Rc<[u8]>) {
        if let Some(seen) = self.files.get_mut(&file.path)
            && seen.stamp == file.stamp
        {
            seen.head = Some(Rc::clone(head));
        }
    }

    /// Lists the directory at entry path `path` with real location `dir`. Verifies that the paths
    /// still agree at each level before opening. Reads at most `ENTRY_LIMIT + 1` names, enough to
    /// detect overflow.
    pub(super) fn names(&mut self, path: &Path, dir: &Path) -> Option<Names> {
        if let Some((real, names)) = self.folders.get(path)
            && real == dir
        {
            return Some(Rc::clone(names));
        }
        // Open through the same local directory handles to prevent redirection before enumeration.
        let (_, mut handles) = paths::resource_member(path, dir, FileType::Directory)
            .filter(|(real, _)| real == dir)?;
        let names: Names = handles
            .open(dir, FileType::Directory)
            .and_then(disk::directory_names)
            .ok()?
            .take(ENTRY_LIMIT + 1)
            .map(Result::ok)
            .collect();
        if names.iter().all(Option::is_some) {
            let seen = (dir.to_owned(), Rc::clone(&names));
            self.folders.insert(path.to_owned(), seen);
        }
        Some(names)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/sources/observed.rs"]
mod tests;
