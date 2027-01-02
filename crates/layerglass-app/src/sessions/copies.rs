//! Stores each session database copy in a private directory and deletes it when the connection is
//! released. Directory locks protect active copies during cleanup after a previous crash.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use layerglass_core::{SessionCloner, SessionError, local_path, open_local_subdirectory};
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use crate::data_file::data_directory;

const FOLDER: &str = "SessionCopies";
const MAIN: &str = "session.db";
const WAL: &str = "session.db-wal";
const MAX_COPY: u64 = 1_000_000_000;
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The data directory for this snapshot.
pub(crate) struct Copies(pub(crate) PathBuf);

impl SessionCloner for Copies {
    /// Prefers cloning from the original file descriptor to avoid reopening by path. Limits the
    /// number of bytes copied across volumes.
    fn copy(
        &self,
        main: &File,
        wal: Option<&File>,
    ) -> Result<Box<dyn AsRef<Path> + Send>, SessionError> {
        let dir = CopyDirectory::create(&self.0)?;
        let size = main
            .metadata()?
            .len()
            .saturating_add(wal.map(File::metadata).transpose()?.map_or(0, |m| m.len()));
        copy(main, &dir.folder, MAIN, size)?;
        if let Some(wal) = wal {
            copy(wal, &dir.folder, WAL, size)?;
        }
        Ok(Box::new(dir))
    }
}

/// Handles for the directory and its parent. Only the session opened here holds the child directory
/// lock.
struct CopyDirectory {
    root: File,
    folder: File,
    name: String,
    path: PathBuf,
}

impl CopyDirectory {
    /// Locks the parent directory before cleanup and creation so another window can't delete a
    /// newly created directory before it's locked.
    fn create(data: &Path) -> io::Result<Self> {
        let parent = data_directory(data, true)?;
        match fs::mkdirat(&parent, FOLDER, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
        let root = open_local_subdirectory(&parent, OsStr::new(FOLDER))?;
        fs::fchmod(&root, Mode::RWXU)?;
        fs::flock(&root, FlockOperation::LockExclusive)?;
        clean(&root)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("copy-{}-{number}", std::process::id());
        fs::mkdirat(&root, name.as_str(), Mode::RWXU)?;
        let folder = open_local_subdirectory(&root, OsStr::new(&name))?;
        fs::flock(&folder, FlockOperation::LockExclusive)?;
        fs::flock(&root, FlockOperation::Unlock)?;
        let path = local_path(data)?.join(FOLDER).join(&name).join(MAIN);
        Ok(Self {
            root,
            folder,
            name,
            path,
        })
    }
}

impl AsRef<Path> for CopyDirectory {
    /// Provides the path to the copy. SQLite rebuilds its own shared memory in the same directory.
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for CopyDirectory {
    /// Releases this copy even if the caller cancels or the copy fails to open. If removal fails,
    /// cleanup retries when the next copy directory is created.
    fn drop(&mut self) {
        let _ = remove(&self.root, &self.folder, &self.name);
    }
}

/// Cleans up only unlocked directories that match the app's naming convention. Never follows
/// symbolic links.
fn clean(root: &File) -> io::Result<()> {
    for entry in fs::Dir::read_from(root)? {
        let entry = entry?;
        let name = OsStr::from_bytes(entry.file_name().to_bytes());
        let Some(name) = name.to_str() else { continue };
        let Some((pid, number)) = name
            .strip_prefix("copy-")
            .and_then(|tail| tail.split_once('-'))
        else {
            continue;
        };
        if pid.parse::<u32>().is_err() || number.parse::<u64>().is_err() {
            continue;
        }
        let folder = match open_local_subdirectory(root, OsStr::new(name)) {
            Ok(folder) => folder,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        match fs::flock(&folder, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => remove(root, &folder, name)?,
            Err(Errno::WOULDBLOCK) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Deletes only the specific files this app creates. Never recursively deletes other contents.
fn remove(root: &File, folder: &File, name: &str) -> io::Result<()> {
    for file in [MAIN, WAL, "session.db-shm", "session.db-journal"] {
        match fs::unlinkat(folder, file, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(error) => return Err(error.into()),
        }
    }
    match fs::unlinkat(root, name, AtFlags::REMOVEDIR) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Uses the system clone call to distinguish copy-on-write from ordinary copying so the standard
/// library can't silently fall back to a full copy.
fn copy(source: &File, dir: &File, name: &str, size: u64) -> Result<(), SessionError> {
    #[cfg(target_os = "macos")]
    match fs::fclonefileat(source, dir, name, fs::CloneFlags::NOOWNERCOPY) {
        Ok(()) => {
            let file = fs::openat(
                dir,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?;
            fs::fchmod(&file, Mode::RUSR | Mode::WUSR).map_err(io::Error::from)?;
            return Ok(());
        }
        Err(Errno::XDEV | Errno::NOTSUP | Errno::NOSYS | Errno::INVAL) => {}
        Err(error) => return Err(io::Error::from(error).into()),
    }
    full_copy(source, dir, name, size)
}

/// Limits full copies of the database and WAL to a combined 1 GB if the source volume doesn't
/// support cloning or the data directory is on another volume.
fn full_copy(source: &File, dir: &File, name: &str, size: u64) -> Result<(), SessionError> {
    if size > MAX_COPY {
        return Err(SessionError::TooLarge);
    }
    let mut out = File::from(
        fs::openat(
            dir,
            name,
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(io::Error::from)?,
    );
    let length = source.metadata()?.len();
    // Rewind before copying because the handle may have already read part of the file.
    let mut source = source;
    source.rewind()?;
    let copied = io::copy(&mut source.take(length.min(size)), &mut out)?;
    if copied != length {
        return Err(SessionError::Busy);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/copies.rs"]
mod tests;
