//! Checks the disk to determine whether a path names a symbolic link, a file, or a directory, or
//! whether it's missing. `paths.rs` uses these checks to follow symbolic links and identify actual
//! files and directories.
//!
//! One scan can check the same directories tens of thousands of times as it walks file paths from
//! the root. Cache lookups and resolved paths until the progress callback returns, then start a
//! fresh cache because files may have changed. Opening files and listing directories bypass the
//! cache. Once the scan ends, opening a file or revealing a secret checks the disk again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
#[cfg(unix)]
use std::os::unix::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};

use crate::fs::read_scope::{FileType, Stat};
#[cfg(unix)]
use rustix::fs::Dir;

use crate::{fs::paths, fs::read_scope};

/// What the path itself represents on disk, without following symbolic links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// A symbolic link and its target as written, or `None` if the target can't be read.
    Link(Option<PathBuf>),
    File,
    Dir,
    Other,
    Missing,
    /// Mount information is insufficient, the volume is remote, or the entry is a cloud placeholder
    /// that hasn't been downloaded. No further path components can be queried.
    Unavailable,
}

/// The result of following a path with [`paths::follow_with`].
type Followed = Result<(PathBuf, bool, bool), paths::Unreachable>;

/// Lookup results cached for one scan.
#[derive(Default)]
struct Memory {
    /// What each path itself represents.
    seen: HashMap<PathBuf, Seen>,
    /// Where each path resolves.
    followed: HashMap<PathBuf, Followed>,
}

thread_local! {
    /// The scanning thread caches paths it checks during this scan. Other threads still query the
    /// disk directly when opening files.
    static REMEMBERED: RefCell<Option<Memory>> = const { RefCell::new(None) };
}

/// Checks whether a scan is in progress and cached results are in use.
pub(crate) fn remembering() -> bool {
    REMEMBERED.with(|r| r.borrow().is_some())
}

/// Identifies the path itself. Queries the disk at most once per path while the same cache is
/// active.
pub(crate) fn look(path: &Path) -> Seen {
    look_with(path, || read_scope::entry(path))
}

/// Reuses the parent directory descriptor held for this traversal when resolving multiple
/// components along the same path.
pub(crate) fn look_along(path: &Path, entries: &mut read_scope::Entries) -> Seen {
    look_with(path, || entries.entry(path))
}

/// Shares the scan's metadata cache. Calls `entry` to query the disk only for a component that
/// isn't cached.
fn look_with(path: &Path, entry: impl FnOnce() -> io::Result<(Stat, Option<PathBuf>)>) -> Seen {
    if !read_scope::allows(path) {
        return Seen::Unavailable;
    }
    let known = REMEMBERED.with(|r| r.borrow().as_ref().and_then(|m| m.seen.get(path).cloned()));
    if let Some(seen) = known {
        return seen;
    }
    let seen = classify(entry());
    REMEMBERED.with(|r| {
        if let Some(remembered) = r.borrow_mut().as_mut() {
            remembered.seen.insert(path.to_path_buf(), seen.clone());
        }
    });
    seen
}

/// Returns the cached destination or calls `follow` if the path is uncached or caching is paused.
pub(crate) fn followed(path: &Path, follow: impl FnOnce() -> Followed) -> Followed {
    let known = REMEMBERED.with(|r| {
        let memory = r.borrow();
        memory.as_ref().and_then(|m| m.followed.get(path).cloned())
    });
    if let Some(found) = known {
        return found;
    }
    let found = follow();
    REMEMBERED.with(|r| {
        if let Some(remembered) = r.borrow_mut().as_mut() {
            remembered
                .followed
                .insert(path.to_path_buf(), found.clone());
        }
    });
    found
}

/// Maps the final component's attributes to the type or failure reason needed for path resolution.
fn classify(entry: io::Result<(Stat, Option<PathBuf>)>) -> Seen {
    match entry {
        Ok((stat, link)) => match read_scope::kind(&stat) {
            FileType::Symlink => Seen::Link(link),
            FileType::RegularFile => Seen::File,
            FileType::Directory => Seen::Dir,
            _ => Seen::Other,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Seen::Missing,
        Err(_) => Seen::Unavailable,
    }
}

/// Checks whether the final component itself is a symbolic link. Verifies each parent directory
/// first so a metadata query can't follow a link to a remote location.
pub(crate) fn is_link(path: &Path) -> bool {
    let Some(parent) = path.parent().and_then(paths::real_dir) else {
        return false;
    };
    let Some(name) = path.file_name() else {
        return false;
    };
    matches!(look(&parent.join(name)), Seen::Link(_))
}

/// Gets child names from a verified directory descriptor. Resolves links and checks permissions
/// when each child is accessed.
pub(crate) fn read_dir(
    path: &Path,
) -> io::Result<impl Iterator<Item = io::Result<OsString>> + use<>> {
    let _fresh = Remembering::pause();
    let mut entries = read_scope::Entries::default();
    let (real, _) = paths::follow_existing(path, &mut entries)?;
    directory_names(entries.open(&real, FileType::Directory)?)
}

/// Lists entries through a directory handle whose path has been verified one component at a time.
/// Resource previews and root directory registration see the same object.
pub(crate) fn directory_names(
    handle: std::fs::File,
) -> io::Result<impl Iterator<Item = io::Result<OsString>> + use<>> {
    #[cfg(windows)]
    {
        let directory = cap_std::fs::Dir::from_std_file(handle);
        Ok(directory
            .entries()?
            .map(|entry| entry.map(|value| value.file_name())))
    }
    #[cfg(unix)]
    {
        let directory = Dir::new(handle)?;
        Ok(directory.filter_map(|result| match result {
            Ok(entry) => {
                let name = entry.file_name().to_bytes();
                (name != b"." && name != b"..").then(|| Ok(OsString::from_vec(name.to_vec())))
            }
            Err(error) => Some(Err(error.into())),
        }))
    }
}

/// Controls path caching on this thread. Dropping the guard restores the previous cache, if any.
pub(crate) struct Remembering(Option<Memory>);

impl Remembering {
    /// Starts caching path lookups until the returned guard is dropped.
    pub(crate) fn start() -> Self {
        Self(REMEMBERED.with(|r| r.replace(Some(Memory::default()))))
    }

    /// Temporarily bypasses the scan cache to recheck each path component just before opening a
    /// file or listing a directory. Restores the scan's original cache afterward.
    pub(crate) fn pause() -> Self {
        Self(REMEMBERED.with(|r| r.take()))
    }
}

impl Drop for Remembering {
    /// Discards the current cache or ends a pause, even on early return.
    fn drop(&mut self) {
        REMEMBERED.with(|r| r.replace(self.0.take()));
    }
}

#[cfg(test)]
#[path = "../../tests/unit/fs/disk.rs"]
mod tests;
