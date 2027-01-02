//! Uses one system mount table per read operation. The native macOS adapter supplies the kernel's
//! cached table via getfsstat(MNT_NOWAIT). Rust checks whether it can enter each path component
//! before querying it. Reading stops if the table is missing, empty, or malformed. Nested
//! operations reuse the outer table and restore the previous environment on exit. See
//! <https://github.com/apple-oss-distributions/xnu/blob/main/bsd/man/man2/getfsstat.2>.

/// Accesses actual files one component at a time from verified directory descriptors.
#[cfg(unix)]
mod descriptor;
#[cfg(windows)]
#[path = "read_scope/windows.rs"]
mod descriptor;
/// Applies canonical decomposition and case folding to macOS file system names.
mod volume_path;

use std::cell::RefCell;
#[cfg(unix)]
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read as _};
use std::marker::PhantomData;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

#[cfg(windows)]
pub(crate) use descriptor::{FileType, Stat};
#[cfg(unix)]
pub(crate) use rustix::fs::{FileType, Stat};

/// Interprets platform-specific types only at the read boundary.
#[cfg(unix)]
pub(crate) fn kind(stat: &Stat) -> FileType {
    FileType::from_raw_mode(stat.st_mode)
}
/// The Windows adapter already checks the type when reading the handle.
#[cfg(windows)]
pub(crate) fn kind(stat: &Stat) -> FileType {
    stat.kind
}

use crate::fs::paths;

/// Darwin's MNT_LOCAL flag indicates a locally stored file system. The value comes from sys/mount.h
/// in the macOS SDK.
pub const LOCAL_VOLUME_FLAG: u32 = 0x0000_1000;

/// One row of the operating system's mount table. The native adapter supplies raw fields and Rust
/// applies the read rules.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct MountedVolume {
    /// Raw path bytes from f_mntonname, excluding the trailing NUL. Preserving the bytes prevents a
    /// lossy conversion from making another path look local.
    pub path: Vec<u8>,
    /// The original f_flags value from which Rust reads MNT_LOCAL.
    pub flags: u32,
}

/// A validated mount entry ready for path comparisons.
#[derive(Clone, PartialEq, Eq)]
struct Volume {
    /// A Unicode-folded absolute path whose prefixes are compared component by component.
    path: PathBuf,
    local: bool,
}

/// The mount table for this operation. `None` means the whole table is unavailable and no path can
/// be traversed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Volumes(Option<Vec<Volume>>);

/// Returns a copy of the current table. A partial reread reuses the old index only if the entire
/// validated mount table matches. This copy grants no access.
pub(crate) fn current_volumes() -> Option<Volumes> {
    CURRENT.with(|current| current.borrow().as_ref().map(|env| env.volumes.clone()))
}

impl Volumes {
    /// Validates the raw mount table. A single malformed row rules out the entire table for this
    /// operation. Otherwise, skipping a remote mount could make its local parent volume appear to
    /// cover the path.
    fn new(rows: Option<Vec<MountedVolume>>) -> Self {
        let parsed = rows.filter(|rows| !rows.is_empty()).and_then(|rows| {
            rows.into_iter()
                .map(|row| {
                    let written = std::str::from_utf8(&row.path).ok()?;
                    let path = Path::new(written);
                    if written.contains('\0')
                        || !path.is_absolute()
                        || path
                            .components()
                            .any(|part| matches!(part, Component::ParentDir))
                    {
                        return None;
                    }
                    Some(Volume {
                        path: volume_path::key(path)?,
                        local: row.flags & LOCAL_VOLUME_FLAG != 0,
                    })
                })
                .collect()
        });
        Self(parsed)
    }

    /// Allows a lookup only if the path has a known local ancestor volume and no remote ancestor
    /// volume. Even a local volume mounted under a remote one requires crossing a remote directory.
    fn allows(&self, path: &Path) -> bool {
        let Some(volumes) = &self.0 else { return false };
        let Some(path) = volume_path::key(path) else {
            return false;
        };
        // Reject automount locations even before their mounts appear. The comparison key also
        // covers Unicode aliases of these names.
        if paths::is_network(&path) {
            return false;
        }
        let mut local = false;
        for volume in volumes
            .iter()
            .filter(|volume| path.starts_with(&volume.path))
        {
            if !volume.local {
                return false;
            }
            local = true;
        }
        local
    }
}

/// State reusable within one read operation, including the mount table, decisions based on it, and
/// the most recently opened chain of directories.
struct Environment {
    volumes: Volumes,
    /// Shared parent directories are checked repeatedly in one operation. Caches only path string
    /// comparisons against the mount table. A nested operation that replaces the table also
    /// replaces this cache.
    decisions: std::collections::HashMap<std::ffi::OsString, bool>,
    /// Directories opened during the last path traversal. The next traversal can reuse them only
    /// after verifying their identities at each level. See `Entries`.
    #[cfg(unix)]
    levels: Vec<descriptor::Level>,
}

impl Environment {
    /// Bounds the mount decision cache for one operation. New paths still get checked against the
    /// entire table once the cache is full.
    const PATH_LIMIT: usize = 4096;

    /// Checks whether the path can be entered. Reuses a previous decision only for identical raw
    /// bytes. The caller opening the path checks directory identity and device at each level.
    fn allows(&mut self, path: &Path) -> bool {
        if let Some(allowed) = self.decisions.get(path.as_os_str()) {
            return *allowed;
        }
        let allowed = self.volumes.allows(path);
        if self.decisions.len() < Self::PATH_LIMIT {
            self.decisions.insert(path.as_os_str().to_owned(), allowed);
        }
        allowed
    }
}

thread_local! {
    /// Each thread holds its own environment for the current operation. A scan never shares its
    /// mount table with a thread opening a file.
    static CURRENT: RefCell<Option<Environment>> = const { RefCell::new(None) };
}

/// Controls the lifetime of a read environment. The caller holds this guard from the start of an
/// operation. It restores the previous environment automatically on completion or early return and
/// must stay on the thread that created it.
pub struct ReadScope {
    /// The environment before replacement. At the outermost level, `Some(None)` means there was no
    /// previous environment. This field is `None` when reusing an outer environment.
    previous: Option<Option<Environment>>,
    /// Keeps the guard on its original thread so `Drop` can't restore the environment on the wrong
    /// thread.
    thread: PhantomData<Rc<()>>,
}

impl ReadScope {
    /// Starts a read scope with an explicitly supplied mount table. Tests can nest different
    /// in-memory tables and restore the outer one on exit.
    pub fn new(volumes: Option<Vec<MountedVolume>>) -> Self {
        let previous = CURRENT.with(|current| {
            current.replace(Some(Environment {
                volumes: Volumes::new(volumes),
                decisions: Default::default(),
                #[cfg(unix)]
                levels: Vec::new(),
            }))
        });
        Self {
            previous: Some(previous),
            thread: PhantomData,
        }
    }

    /// Calls `source` once for a top-level operation. Reuses an existing outer environment for
    /// nested operations such as the rescan when adding a folder.
    pub fn start_with(source: impl FnOnce() -> Option<Vec<MountedVolume>>) -> Self {
        if CURRENT.with(|current| current.borrow().is_some()) {
            return Self {
                previous: None,
                thread: PhantomData,
            };
        }
        Self::new(source())
    }
}

impl Drop for ReadScope {
    /// Restores the previous table when leaving this read scope, including the case where there was
    /// no prior read environment.
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            CURRENT.with(|current| current.replace(previous));
        }
    }
}

/// Takes the retained directories out of the current read environment, temporarily leaving its
/// directory list empty.
#[cfg(unix)]
fn take_levels() -> Vec<descriptor::Level> {
    CURRENT.with(|current| {
        current
            .borrow_mut()
            .as_mut()
            .map(|environment| std::mem::take(&mut environment.levels))
            .unwrap_or_default()
    })
}

/// Retains the directories opened during a traversal in the current read environment. Closes them
/// immediately if there's no environment.
#[cfg(unix)]
fn keep_levels(levels: Vec<descriptor::Level>) {
    CURRENT.with(|current| {
        if let Some(environment) = current.borrow_mut().as_mut() {
            environment.levels = levels;
        }
    });
}

/// Checks access before each path lookup. Denies access without an explicit read environment so new
/// callers can't accidentally bypass the safeguards.
pub(crate) fn allows(path: &Path) -> bool {
    #[cfg(windows)]
    if !descriptor::local_drive(path) {
        return false;
    }
    path.is_absolute()
        && CURRENT.with(|current| {
            current
                .borrow_mut()
                .as_mut()
                .is_some_and(|table| table.allows(path))
        })
}

/// Follows each link in a local path and returns a path for further use. Allows a missing
/// destination so the app can create directories when saving its preferences. The Rust app
/// interface uses this internal library function. It isn't exported through UniFFI.
pub fn local_path(path: &Path) -> io::Result<PathBuf> {
    paths::try_follow(path).map_err(|_| denied())
}

/// The maximum number of bytes to read from a file at once. Larger configurations aren't parsed,
/// but the detail view can still show the source text in sections.
pub(crate) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Enforces a byte limit during internal reads such as login summaries and read-only metadata.
pub(crate) fn read_local_file_with_limit(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let _fresh = crate::fs::disk::Remembering::pause();
    let mut entries = Entries::default();
    let (real, _) = paths::follow_existing(path, &mut entries)?;
    let file = entries.open(&real, FileType::RegularFile)?;
    read_limited(file, limit)
}

/// Checks the open file's size, then reads at most the limit plus one byte. This enforces the
/// budget even if the file grows after the check.
pub(crate) fn read_limited(file: File, limit: u64) -> io::Result<Vec<u8>> {
    let too_large = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds the read size limit",
        )
    };
    if file.metadata()?.len() > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Opens a resolved local regular file for reading its contents through the retained descriptor.
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    descriptor::open(path, FileType::RegularFile).map(|(file, _)| file)
}

/// Opens a resolved local directory. The app uses this to bind preference writes to the verified
/// directory.
pub fn open_local_directory(path: &Path) -> io::Result<File> {
    descriptor::open(path, FileType::Directory).map(|(file, _)| file)
}

/// Reads a file from a verified directory. The app uses the same directory descriptor to read
/// preferences and back up corrupt files.
#[cfg(unix)]
pub fn read_local_entry(directory: &File, name: &OsStr, limit: u64) -> io::Result<Vec<u8>> {
    read_limited(open_local_entry(directory, name)?, limit)
}

/// Opens a regular file in a directory verified during the same operation. The entry name can't
/// contain path separators or lead outside the directory through a link.
#[cfg(unix)]
pub(crate) fn open_local_entry(directory: &File, name: &OsStr) -> io::Result<File> {
    if Path::new(name).file_name() != Some(name) {
        return Err(denied());
    }
    let stat = rustix::fs::fstat(directory)?;
    descriptor::open_child(directory, name, &stat, FileType::RegularFile, false)
        .map(|(file, _)| file)
}

/// Verifies and opens a direct child directory the app just created. Subsequent operations reuse
/// this directory object.
#[cfg(unix)]
pub fn open_local_subdirectory(directory: &File, name: &OsStr) -> io::Result<File> {
    if Path::new(name).file_name() != Some(name) {
        return Err(denied());
    }
    let stat = rustix::fs::fstat(directory)?;
    descriptor::open_child(directory, name, &stat, FileType::Directory, false)
        .map(|(directory, _)| directory)
}

/// The standard error for reads denied by the safeguards. Keeps file contents out of logs.
pub(crate) fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "couldn't confirm that the path is on a local volume",
    )
}

/// Checks the kernel's SF_DATALESS flag for a placeholder that hasn't been downloaded. Files,
/// directories, and symbolic links all undergo this check first.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn dataless_flags(flags: u32) -> bool {
    /// The flag in the macOS SDK's sys/stat.h indicating that content isn't stored locally yet.
    const SF_DATALESS: u32 = 0x4000_0000;
    flags & SF_DATALESS != 0
}

/// Checks metadata for a resolved path without relying on absolute path access that could be
/// redirected by a change during traversal.
pub(crate) fn metadata(path: &Path) -> io::Result<Stat> {
    let _fresh = crate::fs::disk::Remembering::pause();
    let mut entries = Entries::default();
    paths::follow_existing(path, &mut entries).map(|(_, stat)| stat)
}

/// Inspects the final component during resolution without accessing its symbolic link target.
pub(crate) fn entry(path: &Path) -> io::Result<(Stat, Option<PathBuf>)> {
    Entries::default().entry(path)
}

pub(crate) use descriptor::Entries;

#[cfg(windows)]
impl ReadScope {
    /// Allows only local fixed drives on the current thread. Drive type, directories, and offline
    /// attributes are checked again before opening each component.
    pub fn windows() -> Self {
        let drives = (b'A'..=b'Z')
            .map(|letter| format!("{}:\\", char::from(letter)))
            .filter(|root| descriptor::local_drive(Path::new(root)))
            .map(|root| MountedVolume {
                path: root.into_bytes(),
                flags: LOCAL_VOLUME_FLAG,
            })
            .collect();
        Self::new(Some(drives))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/fs/read_scope.rs"]
mod tests;
