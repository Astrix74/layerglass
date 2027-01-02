//! Resolves paths against the local mount table before and after edits. Undo writes only through
//! the directory descriptor for the original target, preserving the symbolic link at the entry
//! path.

use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use layerglass_core::{Roots, local_path, open_local_directory, read_local_entry};
use layerglass_core::{mask, sensitive};
use rustix::fs::{self, AtFlags, Mode, OFlags};
use rustix::io::Errno;

use crate::model::Reach;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The complete bytes and permissions of an existing file. An outer `None` distinguishes a missing
/// file from an empty one.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub(super) struct Version {
    pub bytes: Vec<u8>,
    pub mode: fs::RawMode,
}

/// Locations this run can write to in addition to the working directory.
#[derive(Clone, Copy, Default)]
pub(crate) struct Allowed<'a> {
    /// Entry paths registered by the scan. Only these paths in a project may link outside it.
    pub own: &'a [PathBuf],
    /// The tool's personal locations outside its configuration directory. Global changes may write
    /// to them.
    pub places: &'a [&'static str],
}

/// Checks whether the path matches the file specified by `place`. A location containing `<name>`
/// covers all files under the directory preceding it.
fn placed(home: &Path, place: &str, path: &Path) -> bool {
    let Some(place) = place.strip_prefix("~/") else {
        return false;
    };
    match place.split_once("/<") {
        Some((folder, _)) => {
            let folder = home.join(folder);
            path != folder && path.starts_with(folder)
        }
        None => path == home.join(place),
    }
}

/// A revision explicitly selects a scope. Even a registered symbolic link's actual target must stay
/// within it.
pub(crate) fn within_selection(
    roots: &Roots,
    agent: &layerglass_core::agents::Agent,
    reach: Reach,
    folder: &Path,
    files: &[crate::model::PlannedFile],
) -> bool {
    let (Ok(root), Ok(home), Ok(personal)) = (
        local_path(folder),
        local_path(&agent.home),
        local_path(&roots.home),
    ) else {
        return false;
    };
    files.iter().all(|file| {
        let path = match file.path.strip_prefix("~/") {
            Some(relative) => roots.home.join(relative),
            None => folder.join(&file.path),
        };
        let Ok(target) = local_path(&path) else {
            return false;
        };
        let global = target.starts_with(&home)
            || agent
                .places
                .iter()
                .any(|place| placed(&personal, place, &target));
        match reach {
            Reach::Project => target.starts_with(&root) && !global,
            Reach::Global => root == home && global,
        }
    })
}

/// The nearest existing directory above the target.
pub(super) fn existing_folder(target: &Path) -> Option<&Path> {
    for parent in target.ancestors().skip(1) {
        match open_local_directory(parent) {
            Ok(_) => return Some(parent),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    None
}

/// Resolves a filename in the suggestion to its entry path and checks both its spelling and its
/// actual location.
pub(crate) fn planned(
    roots: &Roots,
    folder: &Path,
    reach: Reach,
    written: &str,
    allowed: Allowed<'_>,
) -> Option<PathBuf> {
    if written.trim().is_empty()
        || written.ends_with('/')
        || written.chars().any(char::is_control)
        || written.contains("••••••••")
        || mask(written) != written
    {
        return None;
    }
    let path = Path::new(written);
    if path.components().any(|part| part == Component::ParentDir) {
        return None;
    }
    let path = match reach {
        Reach::Project if !path.is_absolute() && !written.starts_with('~') => folder.join(path),
        Reach::Global if written.starts_with("~/") => roots.home.join(written.strip_prefix("~/")?),
        Reach::Global if path.is_absolute() => path.to_owned(),
        _ => return None,
    };
    let root = local_path(folder).ok()?;
    let target = local_path(&path).ok()?;
    let within = path.starts_with(folder) || path.starts_with(&root);
    let personal = reach == Reach::Global
        && allowed
            .places
            .iter()
            .any(|place| placed(&roots.home, place, &path));
    let registered = allowed.own.contains(&path);
    if !(within || personal)
        || target == root
        || (reach == Reach::Project && !target.starts_with(&root) && !registered)
        || sensitive(&path)
        || sensitive(&target)
    {
        return None;
    }
    let parent = existing_folder(&target)?;
    let direct = target.parent() == Some(parent);
    // Don't grant the tool write access to the entire home folder for one file.
    let reachable = if target.starts_with(&root) {
        parent.starts_with(&root)
    } else {
        (within && direct) || !local_path(&roots.home).ok()?.starts_with(parent)
    };
    if !reachable || (direct && !regular_or_missing(&target)) {
        return None;
    }
    Some(path)
}

/// Requires an existing path to be a regular file so the tool never receives a directory, pipe, or
/// hard-linked file to edit.
fn regular_or_missing(path: &Path) -> bool {
    let Some((dir, name)) = path.parent().zip(path.file_name()) else {
        return false;
    };
    let Ok(dir) = open_local_directory(dir) else {
        return false;
    };
    match fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => {
            stat.st_nlink == 1
                && fs::FileType::from_raw_mode(stat.st_mode) == fs::FileType::RegularFile
        }
        Err(error) => error == Errno::NOENT,
    }
}

/// A regular file in the same directory can still be checked if its contents are unreadable.
/// Nonregular files and redirected symbolic links cause an immediate error.
#[derive(PartialEq, Eq, Hash)]
pub(super) enum Current {
    Read(Option<Version>),
    Unreadable { stamp: Stamp, detail: String },
}

/// File identity and modification time confirm that both operations saw the same unreadable
/// content.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct Stamp {
    device: i128,
    inode: u64,
    size: i64,
    mode: fs::RawMode,
    modified: (i64, i128),
    changed: (i64, i128),
}

impl Stamp {
    /// Accepts only regular files with no other hard links.
    fn read(dir: &File, name: &std::ffi::OsStr) -> io::Result<Self> {
        let stat = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if stat.st_nlink != 1
            || fs::FileType::from_raw_mode(stat.st_mode) != fs::FileType::RegularFile
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(Self {
            device: stat.st_dev.into(),
            inode: stat.st_ino,
            size: stat.st_size,
            mode: Mode::from_raw_mode(stat.st_mode).bits(),
            modified: (stat.st_mtime, stat.st_mtime_nsec.into()),
            changed: (stat.st_ctime, stat.st_ctime_nsec.into()),
        })
    }
}

/// Compares file identities only if the entry paths or resolved paths match except for case. Keeps
/// the candidate original for a final check because the file may already be gone when the tool
/// reports the edit.
pub(super) fn same_file(
    path: &Path,
    target: Option<&Path>,
    saved: &Path,
    previous: &Path,
    reported: bool,
) -> bool {
    if path == saved || target == Some(previous) {
        return true;
    }
    let Some(target) = target else { return false };
    let same_spelling = |a: &Path, b: &Path| {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
            || matches!((a.to_str(), b.to_str()), (Some(a), Some(b)) if !a.is_ascii() && a.to_lowercase() == b.to_lowercase())
    };
    if !same_spelling(path, saved) && !same_spelling(target, previous) {
        return false;
    }
    let identity = |file: &Path| -> io::Result<_> {
        let parent = file.parent().ok_or(ErrorKind::InvalidInput)?;
        let name = file.file_name().ok_or(ErrorKind::InvalidInput)?;
        let stamp = Stamp::read(&open_local_directory(parent)?, name)?;
        Ok((stamp.device, stamp.inode))
    };
    match (identity(target), identity(previous)) {
        (Ok(left), Ok(right)) => left == right,
        (Err(error), _) | (_, Err(error)) => reported && error.kind() == ErrorKind::NotFound,
    }
}

/// Both backup and verification of edits require complete file contents. An unreadable file can't
/// be treated as missing.
pub(super) fn read(path: &Path, target: &Path) -> io::Result<Option<Version>> {
    match current(path, target)? {
        Current::Read(version) => Ok(version),
        Current::Unreadable { detail, .. } => Err(io::Error::other(detail)),
    }
}

/// Checks only verified entry paths and targets on both sides of the comparison. Even if the file
/// can't be read, the user can still choose to restore it.
pub(super) fn current(path: &Path, target: &Path) -> io::Result<Current> {
    if sensitive(path)
        || sensitive(target)
        || local_path(path)? != target
        || local_path(target)? != target
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let name = target.file_name().ok_or(ErrorKind::InvalidInput)?;
    let dir = open_local_directory(target.parent().ok_or(ErrorKind::InvalidInput)?);
    let (stamp, dir) = match dir.and_then(|dir| Ok((Stamp::read(&dir, name)?, dir))) {
        Ok(pair) => pair,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Current::Read(None)),
        Err(error) => return Err(error),
    };
    let bytes = read_local_entry(&dir, name, MAX_BYTES);
    if Stamp::read(&dir, name)? != stamp {
        return Err(ErrorKind::ResourceBusy.into());
    }
    Ok(match bytes {
        Ok(bytes) => Current::Read(Some(Version {
            bytes,
            mode: stamp.mode,
        })),
        Err(error) => Current::Unreadable {
            stamp,
            detail: mask(&error.to_string()),
        },
    })
}

/// Counts missing parent directories the tool will create when writing a new file.
pub(super) fn missing_folders(target: &Path) -> u32 {
    let missing = |dir: &&Path| {
        open_local_directory(dir).is_err_and(|error| error.kind() == ErrorKind::NotFound)
    };
    target.ancestors().skip(1).take_while(missing).count() as u32
}

/// An ancestor missing at backup time whose identity was recorded after editing.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Folder {
    path: PathBuf,
    device: u64,
    inode: u64,
}

/// Records directory identities from innermost to outermost. Skips cleanup when identity is
/// uncertain.
pub(super) fn created_folders(target: &Path, count: u32) -> Vec<Folder> {
    target
        .ancestors()
        .skip(1)
        .take(count as usize)
        .filter_map(|path| {
            let meta = open_local_directory(path).ok()?.metadata().ok()?;
            Some(Folder {
                path: path.to_owned(),
                device: meta.dev(),
                inode: meta.ino(),
            })
        })
        .collect()
}

/// Removes each empty directory through its own parent after checking its identity. Leaves symbolic
/// links, nonempty directories, and directories with insufficient permissions untouched.
pub(super) fn remove_folders(target: &Path, folders: &[Folder]) {
    for folder in folders {
        let path = &folder.path;
        if path == target || !target.starts_with(path) {
            continue;
        }
        let Some((parent, name)) = path.parent().zip(path.file_name()) else {
            continue;
        };
        let Ok(dir) = open_local_directory(parent) else {
            continue;
        };
        let Ok(info) = fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
            continue;
        };
        if fs::FileType::from_raw_mode(info.st_mode) == fs::FileType::Directory
            && info.st_dev as u64 == folder.device
            && info.st_ino == folder.inode
        {
            let _ = fs::unlinkat(&dir, name, AtFlags::REMOVEDIR);
        }
    }
}

/// Uses exclusive creation for a temporary file in the original directory. Never reuses a file the
/// user left under the same name.
fn temporary(dir: &File) -> io::Result<(File, String)> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    loop {
        let name = format!(
            ".layerglass-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        match fs::openat(dir, &*name, flags, Mode::RUSR | Mode::WUSR) {
            Ok(file) => return Ok((File::from(file), name)),
            Err(Errno::EXIST) => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// Rechecks the resolved target, parent directory identity, and file contents or unreadable file
/// stamp before replacement or deletion. Deletes a file only if it was originally absent.
pub(super) fn replace(
    path: &Path,
    target: &Path,
    expected: &Current,
    wanted: Option<&Version>,
) -> io::Result<()> {
    let parent = target.parent().ok_or(ErrorKind::InvalidInput)?;
    let name = target.file_name().ok_or(ErrorKind::InvalidInput)?;
    let dir = open_local_directory(parent)?;
    let check = || -> io::Result<()> {
        let original = dir.metadata()?;
        let parent_now = open_local_directory(parent)?.metadata()?;
        if (original.dev(), original.ino()) != (parent_now.dev(), parent_now.ino())
            || &current(path, target)? != expected
        {
            return Err(ErrorKind::ResourceBusy.into());
        }
        Ok(())
    };
    if let Some(version) = wanted {
        let (mut file, temp) = temporary(&dir)?;
        let saved = (|| -> io::Result<()> {
            file.write_all(&version.bytes)?;
            fs::fchmod(&file, Mode::from_raw_mode(version.mode))?;
            file.sync_all()?;
            check()?;
            fs::renameat(&dir, &*temp, &dir, name)?;
            Ok(())
        })();
        if saved.is_err() {
            fs::unlinkat(&dir, &*temp, AtFlags::empty())?;
        }
        saved
    } else {
        check()?;
        fs::unlinkat(&dir, name, AtFlags::empty())?;
        Ok(())
    }
}
