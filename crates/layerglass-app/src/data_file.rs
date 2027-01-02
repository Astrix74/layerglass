//! Reads and saves registrations and preferences in Layerglass's own data directory. Writes use a
//! verified directory descriptor. Each write creates a temporary file exclusively, flushes it to
//! disk, then renames it atomically. If the original can't be parsed, Layerglass moves it aside
//! before saving.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::LayerglassError;

/// Keeps the most recent unreadable original in the same directory.
const UNREADABLE: &str = ".unreadable";

/// The byte limit for both reading and writing app data.
const DATA_BYTES: u64 = 4 * 1024 * 1024;

/// A sequence number for temporary file names within a process. Each process also uses its own
/// process ID.
static NEXT_WRITE: AtomicU64 = AtomicU64::new(0);

/// Normally opens only existing directories for reading. Creates a missing directory under a
/// verified parent only when writing.
fn directory(path: &Path, create: bool) -> io::Result<File> {
    match layerglass_core::open_local_directory(path) {
        Err(error) if create && error.kind() == ErrorKind::NotFound => {}
        result => return result,
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid app data directory",
        ));
    };
    let parent = directory(parent, true)?;
    match fs::mkdirat(&parent, name, Mode::RWXU) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {}
        Err(error) => return Err(error.into()),
    }
    layerglass_core::open_local_subdirectory(&parent, name)
}

/// Follows local symbolic links to the app directory's actual location. Both saves and backups use
/// the open directory descriptor.
pub(crate) fn data_directory(path: &Path, create: bool) -> io::Result<File> {
    directory(&layerglass_core::local_path(path)?, create)
}

/// Includes only the system's reason in the app error. User file contents stay out of the error.
fn cant_save(error: io::Error) -> LayerglassError {
    LayerglassError::CantSave {
        detail: error.to_string(),
    }
}

/// The current state of a data file.
enum Stored<T> {
    /// The file or its data directory doesn't exist yet.
    Missing,
    /// The file exists but can't be parsed. Holds the open data directory so the file can be moved
    /// aside before saving.
    Damaged(File),
    Value(T),
}

/// Reads a data file. Reports failures to open the directory or file separately from corrupt
/// contents.
fn stored<T: DeserializeOwned>(
    data_folder: &Path,
    name: &str,
) -> Result<Stored<T>, LayerglassError> {
    let dir = match data_directory(data_folder, false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Stored::Missing),
        Err(error) => return Err(cant_save(error)),
    };
    match layerglass_core::read_local_entry(&dir, OsStr::new(name), DATA_BYTES) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).map_or(Stored::Damaged(dir), Stored::Value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Stored::Missing),
        // Treat oversized files and anything other than a regular file as corrupt.
        Err(error) if error.kind() == ErrorKind::InvalidData => Ok(Stored::Damaged(dir)),
        Err(error) => Err(cant_save(error)),
    }
}

/// Reads a data file without changing it. Returns `None` if nothing has been saved or the contents
/// are corrupt, so the caller can use defaults. On the next save, `read_to_change` moves the
/// corrupt original aside. Returns an error if the directory or file can't be opened, since a retry
/// may succeed.
pub(crate) fn read<T: DeserializeOwned>(
    data_folder: &Path,
    name: &str,
) -> Result<Option<T>, LayerglassError> {
    Ok(match stored(data_folder, name)? {
        Stored::Value(value) => Some(value),
        Stored::Missing | Stored::Damaged(_) => None,
    })
}

/// Lets Settings distinguish between no previous registrations, a cleared list, and corrupt records
/// when listing registered folders. Returns `None` only if the directory is missing or contains no
/// trace of the data. A corrupt record set aside earlier rules out first use. Leaves the original
/// in place if reading fails.
pub(crate) fn read_checked<T: DeserializeOwned>(
    folder: &Path,
    name: &str,
) -> Result<Option<T>, LayerglassError> {
    let dir = match data_directory(folder, false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cant_save(error)),
    };
    match layerglass_core::read_local_entry(&dir, OsStr::new(name), DATA_BYTES) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| cant_save(ErrorKind::InvalidData.into())),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            for path in [name, &format!("{name}{UNREADABLE}")] {
                if !matches!(
                    fs::statat(&dir, path, AtFlags::SYMLINK_NOFOLLOW),
                    Err(rustix::io::Errno::NOENT)
                ) {
                    return Err(cant_save(ErrorKind::InvalidData.into()));
                }
            }
            Ok(None)
        }
        Err(error) => Err(cant_save(error)),
    }
}

/// Reads the original before an edit. Starts fresh if the file is missing and keeps a copy in the
/// same directory if the contents are corrupt.
pub(crate) fn read_to_change<T: DeserializeOwned>(
    data_folder: &Path,
    name: &str,
) -> Result<Option<T>, LayerglassError> {
    match stored(data_folder, name)? {
        Stored::Value(value) => Ok(Some(value)),
        Stored::Missing => Ok(None),
        Stored::Damaged(dir) => {
            fs::renameat(&dir, name, &dir, format!("{name}{UNREADABLE}").as_str())
                .map_err(|error| cant_save(error.into()))?;
            Ok(None)
        }
    }
}

/// Writes a private temporary file in the same directory, then applies the original permissions if
/// the file already exists. Removes the temporary file on failure.
pub(crate) fn write<T: Serialize + ?Sized>(
    data_folder: &Path,
    name: &str,
    value: &T,
) -> Result<(), LayerglassError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| cant_save(error.into()))?;
    if bytes.len() as u64 > DATA_BYTES {
        return Err(cant_save(io::Error::new(
            ErrorKind::InvalidData,
            "app data exceeds the size limit",
        )));
    }
    let dir = data_directory(data_folder, true).map_err(cant_save)?;
    let mode = match fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile => {
            Mode::from_raw_mode(stat.st_mode)
        }
        Err(rustix::io::Errno::NOENT) => Mode::RUSR | Mode::WUSR,
        Ok(_) => return Err(cant_save(io::Error::from(ErrorKind::PermissionDenied))),
        Err(error) => return Err(cant_save(error.into())),
    };
    let (mut file, temporary) = temporary_file(&dir, name).map_err(cant_save)?;
    let saved = file
        .write_all(&bytes)
        .and_then(|()| fs::fchmod(&file, mode).map_err(Into::into))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::renameat(&dir, temporary.as_str(), &dir, name).map_err(Into::into));
    if let Err(error) = saved {
        let _ = fs::unlinkat(&dir, temporary.as_str(), AtFlags::empty());
        return Err(cant_save(error));
    }
    // The write is complete. Report the successful rename even if syncing the directory fails.
    let _ = dir.sync_all();
    Ok(())
}

/// Leaves old temporary files in place. Tries another name if the first is taken.
fn temporary_file(dir: &File, name: &str) -> io::Result<(File, String)> {
    loop {
        let sequence = NEXT_WRITE.fetch_add(1, Ordering::Relaxed);
        let temporary = format!("{name}.next-{}-{sequence}", std::process::id());
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        match fs::openat(dir, temporary.as_str(), flags, Mode::RUSR | Mode::WUSR) {
            Ok(file) => return Ok((File::from(file), temporary)),
            Err(rustix::io::Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/data_file.rs"]
mod tests;
