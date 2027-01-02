//! Restricts local reads on Windows. Traversal descends only from a fixed drive's root handle,
//! passing one ordinary child name at a time. Rejects offline placeholders and unknown reparse
//! points. See Microsoft's File Attribute Constants for the attributes.

use super::{allows, denied};
use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, MetadataExt, OpenOptions};
use std::{
    ffi::OsStr,
    fs::File,
    io,
    path::{Component, Path, PathBuf, Prefix},
};

/// The four file types needed for disk discovery. Only regular files and directories can be opened.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum FileType {
    /// A regular file eligible for reading.
    RegularFile,
    Directory,
    /// Only the link target path is read and passed back for component-by-component verification.
    Symlink,
    Other,
}

/// File metadata with Windows timestamps converted to Unix seconds as on other platforms.
pub(crate) struct Stat {
    /// The type after checking offline and reparse attributes.
    pub kind: FileType,
    /// The last modification time in Unix seconds.
    pub st_mtime: i64,
    /// The size of a regular file in bytes.
    pub st_size: i64,
}

/// A reparse point that may redirect to another location.
const REPARSE: u32 = 0x400;
/// File data isn't directly readable locally.
const OFFLINE: u32 = 0x1000;
/// Opening the file may trigger a download.
const RECALL_ON_OPEN: u32 = 0x40000;
/// Accessing file contents may trigger a download.
const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
/// Attributes that prevent the scanner from retrieving a file.
const NON_RESIDENT: u32 = OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;

/// Rejects UNC paths, device paths, drive-relative paths, data streams, and DOS device names.
pub(super) fn local_drive(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir)
        || !parts.all(|part| matches!(part,Component::Normal(name) if normal(name)))
    {
        return false;
    }
    let root = format!("{}:\\", char::from(drive));
    winsafe::GetDriveType(Some(&root)) == winsafe::co::DRIVE::FIXED
}

/// Windows normalizes trailing periods, spaces, and some device names with extensions.
fn normal(name: &OsStr) -> bool {
    let Some(value) = name.to_str() else {
        return false;
    };
    let stem = value
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !value.contains([':', '\0'])
        && !value.ends_with(['.', ' '])
        && !matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        )
        && !["LPT", "COM"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|n| {
                n.chars().count() == 1
                    && n.chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
            })
        })
}

/// Verifies attributes before converting them to the type, time, and size used by the scanner.
fn inspect(meta: &Metadata) -> io::Result<Stat> {
    let flags = meta.file_attributes();
    if flags & NON_RESIDENT != 0 {
        return Err(denied());
    }
    let kind = if meta.is_symlink() {
        FileType::Symlink
    } else if flags & REPARSE != 0 {
        return Err(denied());
    } else if meta.is_file() {
        FileType::RegularFile
    } else if meta.is_dir() {
        FileType::Directory
    } else {
        FileType::Other
    };
    const EPOCH_SECONDS: i64 = 11_644_473_600;
    const TICKS: u64 = 10_000_000;
    Ok(Stat {
        kind,
        st_mtime: (meta.last_write_time() / TICKS) as i64 - EPOCH_SECONDS,
        st_size: meta.len().try_into().map_err(|_| denied())?,
    })
}

/// Verifies each directory level so replacing an intermediate directory can't redirect access to
/// another volume. Resolves every level except the root from its open parent.
fn directory(path: &Path) -> io::Result<Dir> {
    if !allows(path) {
        return Err(denied());
    }
    let root = path.ancestors().last().ok_or_else(denied)?;
    let mut dir = Dir::open_ambient_dir(root, cap_std::ambient_authority())?;
    for component in path.components().skip(2) {
        let name = component.as_os_str();
        if inspect(&dir.symlink_metadata(name)?)?.kind != FileType::Directory {
            return Err(denied());
        }
        dir = dir.open_dir_nofollow(name)?;
    }
    Ok(dir)
}

/// Uses the scanner's component-by-component path resolution. For ordinary symbolic links, returns
/// only the target so the local path checks start over from the beginning.
#[derive(Default)]
pub(crate) struct Entries {}
impl Entries {
    /// Inspects the final entry and any symbolic link there without following it automatically.
    pub(crate) fn entry(&mut self, path: &Path) -> io::Result<(Stat, Option<PathBuf>)> {
        if !allows(path) {
            return Err(denied());
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok((inspect(&directory(path)?.dir_metadata()?)?, None));
        };
        let dir = directory(parent)?;
        let stat = inspect(&dir.symlink_metadata(name)?)?;
        let link = if stat.kind == FileType::Symlink {
            let target = dir.read_link_contents(name)?;
            if target.has_root() && !local_drive(&target) {
                return Err(denied());
            }
            Some(target)
        } else {
            None
        };
        Ok((stat, link))
    }

    /// Returns only the metadata at the end of the path.
    pub(crate) fn endpoint(&mut self, path: &Path) -> io::Result<Stat> {
        self.entry(path).map(|(stat, _)| stat)
    }
    /// Opens an entry of the requested type and rechecks the returned handle.
    pub(crate) fn open(&mut self, path: &Path, want: FileType) -> io::Result<File> {
        open(path, want).map(|(file, _)| file)
    }
}

/// Rejects reparse points again at open time and verifies the returned handle's type before reading
/// any contents.
pub(super) fn open(path: &Path, want: FileType) -> io::Result<(File, Stat)> {
    if !allows(path) {
        return Err(denied());
    }
    let file = match want {
        FileType::Directory => directory(path)?.into_std_file(),
        FileType::RegularFile => {
            let dir = directory(path.parent().ok_or_else(denied)?)?;
            let name = path.file_name().ok_or_else(denied)?;
            if inspect(&dir.symlink_metadata(name)?)?.kind != want {
                return Err(denied());
            }
            let mut options = OpenOptions::new();
            options.read(true).follow(FollowSymlinks::No);
            dir.open_with(name, &options)?.into_std()
        }
        _ => return Err(denied()),
    };
    let stat = inspect(&Metadata::from_file(&file)?)?;
    if stat.kind != want || !winapi_util::file::typ(&file)?.is_disk() {
        return Err(denied());
    }
    Ok((file, stat))
}
