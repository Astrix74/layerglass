//! Opens directories one component at a time along paths allowed by the mount table and checks the
//! actual file objects. Both directory listings and file reads use the retained descriptors.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::{self, AtFlags, CWD, FileType, Mode, OFlags, Stat};

use super::{allows, denied};

/// Limits access to metadata for macOS files, directories, and links that haven't been downloaded.
/// The flag comes from the SDK's sys/stat.h.
fn dataless(stat: &Stat) -> bool {
    #[cfg(target_os = "macos")]
    {
        super::dataless_flags(stat.st_flags)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = stat;
        false
    }
}

/// Path resolution allows links. When the resolved path is opened, each component must still be the
/// verified non-link object.
const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK);

/// The Darwin SDK defines O_SEARCH as O_EXEC combined with O_DIRECTORY. Search permission on the
/// parent directory suffices to locate a known file.
#[cfg(target_os = "macos")]
const SEARCH_FLAGS: OFlags = READ_FLAGS
    .union(OFlags::DIRECTORY)
    .union(OFlags::from_bits_retain(0x4000_0000));
/// Linux O_PATH allows access to known children by name. Listing them still requires read
/// permission on the directory.
#[cfg(target_os = "linux")]
const SEARCH_FLAGS: OFlags = READ_FLAGS.union(OFlags::DIRECTORY).union(OFlags::PATH);
/// Other Unix systems use ordinary read-only directory descriptors.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const SEARCH_FLAGS: OFlags = READ_FLAGS.union(OFlags::DIRECTORY);

/// Checks the Darwin descriptor's own mount attributes if the open file is on a different mounted
/// device.
fn check_volume(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if fs::fstatfs(file)?.f_flags & super::LOCAL_VOLUME_FLAG == 0 {
        return Err(denied());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = file;
    Ok(())
}

/// Checks a child through the current directory descriptor and opens it from that same directory.
/// Rejects the child if its identity changes between the check and the open.
pub(super) fn open_child(
    parent: &File,
    name: &OsStr,
    parent_stat: &Stat,
    want: FileType,
    search_only: bool,
) -> io::Result<(File, Stat)> {
    open_known_child(parent, name, parent_stat, want, search_only, None)
}

/// Reads metadata from the same parent directory before opening. Checks the identity recorded
/// during resolution, the type, and the placeholder flag, then verifies the opened file.
fn open_known_child(
    parent: &File,
    name: &OsStr,
    parent_stat: &Stat,
    want: FileType,
    search_only: bool,
    known: Option<Stat>,
) -> io::Result<(File, Stat)> {
    let before = fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if known.is_some_and(|known| !same_object(&known, &before))
        || dataless(&before)
        || FileType::from_raw_mode(before.st_mode) != want
    {
        return Err(denied());
    }
    let flags = if search_only {
        SEARCH_FLAGS
    } else if want == FileType::Directory {
        READ_FLAGS | OFlags::DIRECTORY
    } else {
        READ_FLAGS
    };
    let file = File::from(fs::openat(parent, name, flags, Mode::empty())?);
    let after = fs::fstat(&file)?;
    if !same_object(&before, &after)
        || dataless(&after)
        || FileType::from_raw_mode(after.st_mode) != want
    {
        return Err(denied());
    }
    if after.st_dev != parent_stat.st_dev {
        check_volume(&file)?;
    }
    Ok((file, after))
}

/// Checks whether two metadata queries refer to the same object on disk.
fn same_object(a: &Stat, b: &Stat) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

/// Opens a resolved absolute path. Every mount along the way must be allowed. Each component is
/// accessed from its already open parent directory.
pub(super) fn open(path: &Path, want: FileType) -> io::Result<(File, Stat)> {
    if !allows(path) {
        return Err(denied());
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        // Only the root has no parent. A path ending in `..` also lacks a filename, so don't
        // mistake it for the root when opening it.
        if path.parent().is_some() || want != FileType::Directory {
            return Err(denied());
        }
        return open_root(READ_FLAGS | OFlags::DIRECTORY);
    };
    let mut entries = Entries::default();
    let (directory, stat) = entries.parent(parent)?;
    open_known_child(directory, name, stat, want, false, None)
}

/// Opens the file system root. `flags` determines whether to use it only to locate the next
/// component or to list its contents.
fn open_root(flags: OFlags) -> io::Result<(File, Stat)> {
    let root = File::from(fs::openat(CWD, "/", flags, Mode::empty())?);
    let stat = fs::fstat(&root)?;
    Ok((root, stat))
}

/// One directory level already opened and verified.
pub(super) struct Level {
    path: PathBuf,
    /// A descriptor used only to locate the next component.
    file: File,
    /// The device number, ID, and type verified at open time.
    stat: Stat,
}

/// A chain of directory descriptors used to resolve a path from the root. The read environment
/// retains them after each traversal. On the next traversal, each open parent provides fresh
/// metadata for the next level. If the directory is the same, its descriptor can be reused. If it
/// changed, that level and all levels below it are reopened. Scans often open many files in the
/// same directory in succession. Reuse takes one system call per level while preserving the checks
/// made when reopening.
pub(crate) struct Entries {
    /// The chain from the root to the most recently inspected parent. The first `verified` levels
    /// have been checked in this traversal. The rest come from the previous traversal.
    levels: Vec<Level>,
    /// The number of levels verified in this traversal.
    verified: usize,
    /// The last entry located, used to verify that the same object is opened.
    last: Option<(PathBuf, Stat)>,
}

impl Default for Entries {
    /// Takes the directories retained in the read environment. A concurrent traversal gets an empty
    /// set and opens its own directories from the root.
    fn default() -> Self {
        Self {
            levels: super::take_levels(),
            verified: 0,
            last: None,
        }
    }
}

impl Drop for Entries {
    /// Leaves open directories for the next traversal. They close together when the read
    /// environment ends.
    fn drop(&mut self) {
        super::keep_levels(std::mem::take(&mut self.levels));
    }
}

impl Entries {
    /// Opens the final entry from the parent directory used in this traversal and rechecks its
    /// type, identity, and mount attributes.
    pub(crate) fn open(&mut self, path: &Path, kind: FileType) -> io::Result<File> {
        if !allows(path) {
            return Err(denied());
        }
        let known = self.last_stat(path).ok_or_else(denied)?;
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            let (file, opened) = open(path, kind)?;
            return same_object(&known, &opened)
                .then_some(file)
                .ok_or_else(denied);
        };
        let (directory, stat) = self.parent(parent)?;
        open_known_child(directory, name, stat, kind, false, Some(known)).map(|(file, _)| file)
    }

    /// Inspects the final component itself, including the target path if it's a link. Reads
    /// metadata and the link from the same parent directory to avoid reopening every level from the
    /// root.
    pub(crate) fn entry(&mut self, path: &Path) -> io::Result<(Stat, Option<PathBuf>)> {
        use std::os::unix::ffi::OsStrExt as _;

        if !allows(path) {
            return Err(denied());
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            if path.parent().is_some() {
                return Err(denied());
            }
            let (_, stat) = open_root(SEARCH_FLAGS)?;
            self.last = Some((path.to_owned(), stat));
            return Ok((stat, None));
        };
        let (directory, _) = self.parent(parent)?;
        let stat = fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if dataless(&stat) {
            return Err(denied());
        }
        let link = (FileType::from_raw_mode(stat.st_mode) == FileType::Symlink)
            .then(|| fs::readlinkat(directory, name, Vec::new()).ok())
            .flatten()
            .map(|target| PathBuf::from(OsStr::from_bytes(target.to_bytes())));
        self.last = Some((path.to_owned(), stat));
        Ok((stat, link))
    }

    /// Returns metadata for the resolved destination. If a link points back to an ancestor, looks
    /// up that destination and uses its identity to verify the subsequent open.
    pub(crate) fn endpoint(&mut self, path: &Path) -> io::Result<Stat> {
        if let Some(stat) = self.last_stat(path) {
            return Ok(stat);
        }
        self.entry(path).map(|(stat, _)| stat)
    }

    /// Returns metadata for an entry already inspected during this operation. Reuses it only if the
    /// paths match exactly.
    fn last_stat(&self, path: &Path) -> Option<Stat> {
        self.last
            .as_ref()
            .filter(|(last, _)| last == path)
            .map(|(_, stat)| *stat)
    }

    /// Gets the verified parent directory. When continuing down the same path, opens the next
    /// component directly through its descriptor. Revalidates from the root when switching paths.
    fn parent(&mut self, path: &Path) -> io::Result<(&File, &Stat)> {
        let current = self.levels[..self.verified].last();
        if current.is_none_or(|level| level.path != path) {
            if let Some(name) = path.file_name()
                && current.is_some_and(|level| path.parent() == Some(&level.path))
            {
                self.descend(name, self.last_stat(path))?;
            } else {
                self.walk_from_root(path)?;
            }
        }
        self.levels[..self.verified]
            .last()
            .map(|level| (&level.file, &level.stat))
            .ok_or_else(denied)
    }

    /// Walks from the root to `path` one level at a time. The root directory doesn't change at
    /// runtime, so an open root can be reused directly.
    fn walk_from_root(&mut self, path: &Path) -> io::Result<()> {
        if !allows(path) {
            return Err(denied());
        }
        if self.levels.is_empty() {
            let (file, stat) = open_root(SEARCH_FLAGS)?;
            self.levels.push(Level {
                path: PathBuf::from("/"),
                file,
                stat,
            });
        }
        self.verified = 1;
        for name in path.iter().skip(1) {
            if name == ".." {
                return Err(denied());
            }
            self.descend(name, None)?;
        }
        Ok(())
    }

    /// Enters subdirectory `name` from the last verified level. `known` holds metadata just read at
    /// that level. If absent, looks it up now.
    fn descend(&mut self, name: &OsStr, known: Option<Stat>) -> io::Result<()> {
        let parent = self.levels[..self.verified].last().ok_or_else(denied)?;
        let path = parent.path.join(name);
        let now = match known {
            Some(stat) => stat,
            None => fs::statat(&parent.file, name, AtFlags::SYMLINK_NOFOLLOW)?,
        };
        let kept = self.levels.get(self.verified).is_some_and(|level| {
            level.path == path && same_object(&level.stat, &now) && !dataless(&now)
        });
        if !kept {
            let (file, stat) = open_known_child(
                &parent.file,
                name,
                &parent.stat,
                FileType::Directory,
                true,
                Some(now),
            )?;
            self.levels.truncate(self.verified);
            self.levels.push(Level { path, file, stat });
        }
        self.verified += 1;
        Ok(())
    }
}
