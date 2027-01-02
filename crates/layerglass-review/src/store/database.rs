//! Opens a private database in a verified local directory. Initializes empty databases and upgrades
//! version 2 to version 3. Leaves damaged and unsupported databases in place.

use std::fs::File;
use std::io;
use std::path::Path;

use layerglass_core::{local_path, open_local_directory, open_local_subdirectory};
use rusqlite::{Connection, OpenFlags};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::ReviewError;

const NAME: &str = "improve.sqlite";
const LOCK: &str = "improve.lock";
const VERSION: i64 = 3;

/// Creates directories one level at a time under an open local parent directory without following
/// links that appear along the way.
fn directory(path: &Path) -> io::Result<File> {
    match open_local_directory(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        result => return result,
    }
    let parent = directory(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    match fs::mkdirat(&parent, name, Mode::RWXU) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(e) => return Err(e.into()),
    }
    open_local_subdirectory(&parent, name)
}

/// Uses only regular files owned by the current user. Checks existing journals as well so SQLite
/// can't write elsewhere through an alias.
fn private_files(dir: &File) -> io::Result<()> {
    let uid = rustix::process::geteuid().as_raw();
    if fs::fstat(dir)?.st_uid != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    for suffix in ["", "-journal", "-wal", "-shm"] {
        match fs::statat(dir, format!("{NAME}{suffix}"), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(s)
                if s.st_uid == uid
                    && s.st_nlink == 1
                    && FileType::from_raw_mode(s.st_mode) == FileType::RegularFile => {}
            Err(Errno::NOENT) => {}
            Ok(_) => return Err(io::ErrorKind::PermissionDenied.into()),
            Err(e) => return Err(e.into()),
        }
    }
    fs::fchmod(dir, Mode::RWXU)?;
    Ok(())
}

/// Opens a regular file relative to the verified directory and restricts read and write access to
/// its owner, the current user.
fn private_file(dir: &File, name: &str) -> io::Result<File> {
    let uid = rustix::process::geteuid().as_raw();
    let mode = Mode::RUSR | Mode::WUSR;
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(fs::openat(dir, name, flags | OFlags::CREATE, mode)?);
    let info = fs::fstat(&file)?;
    if info.st_nlink != 1
        || info.st_uid != uid
        || FileType::from_raw_mode(info.st_mode) != FileType::RegularFile
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::fchmod(&file, mode)?;
    Ok(file)
}

/// SQLite needs a path to open its journal. Disallows links when opening the database, then
/// compares the file with the original in the verified directory.
pub(super) fn open(folder: &Path) -> Result<(Connection, File, super::Book), ReviewError> {
    let folder = local_path(folder)?;
    let dir = directory(&folder)?;
    if fs::fstat(&dir).map_err(io::Error::from)?.st_uid != rustix::process::geteuid().as_raw() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
    }
    // If the module reopens immediately after closing, wait for the previous connection to close.
    // This wait is independent of the preferences file and SQLite's own file locks.
    let lock = private_file(&dir, LOCK)
        .and_then(|file| {
            file.lock()?;
            Ok(file)
        })
        .map_err(|error| ReviewError::DatabaseLock {
            detail: error.to_string(),
        })?;
    private_files(&dir)?;
    let file = private_file(&dir, NAME)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut connection = Connection::open_with_flags(folder.join(NAME), flags)?;
    let checked = fs::fstat(&file).map_err(io::Error::from)?;
    let current = open_local_directory(&folder)?;
    let found = fs::statat(&current, NAME, AtFlags::SYMLINK_NOFOLLOW).map_err(io::Error::from)?;
    if (checked.st_dev, checked.st_ino) != (found.st_dev, found.st_ino) {
        return Err(ReviewError::FileChanged { path: NAME.into() });
    }
    connection.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > VERSION {
        return Err(ReviewError::DatabaseTooNew { version });
    }
    let ok: String = connection.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(ReviewError::DatabaseDamaged);
    }
    let book = if version < VERSION {
        let tx = connection.transaction()?;
        match version {
            0 => {
                let objects: u32 =
                    tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
                if objects != 0 {
                    return Err(ReviewError::DatabaseDamaged);
                }
                tx.execute_batch(include_str!("schema.sql"))?;
            }
            2 => {}
            _ => return Err(ReviewError::DatabaseDamaged),
        }
        // Version 3 keeps the version 2 schema. In this transaction, add draft 1 to both original
        // and revised suggestions.
        let mut book = super::load_book(&tx)?;
        for entry in book.entries.values_mut() {
            let entry = std::sync::Arc::make_mut(entry);
            if !entry.suggestion.drafts.is_empty() || !entry.suggestion.turns.is_empty() {
                return Err(ReviewError::DatabaseDamaged);
            }
            entry.suggestion.record_draft(if entry.revised {
                crate::model::DraftAuthor::Tool
            } else {
                crate::model::DraftAuthor::Review
            });
        }
        super::save(&tx, "suggestions", &Default::default(), &book.entries)?;
        let mut differences =
            tx.prepare("SELECT difference FROM changes WHERE difference IS NOT NULL")?;
        for difference in differences.query_map([], |r| r.get::<_, String>(0))? {
            serde_json::from_str::<crate::model::ChangedFile>(&difference?)?;
        }
        drop(differences);
        tx.pragma_update(None, "user_version", VERSION)?;
        tx.commit()?;
        book
    } else {
        let book = super::load_book(&connection)?;
        if book.entries.values().any(|entry| {
            entry
                .suggestion
                .drafts
                .first()
                .is_none_or(|d| d.number != 1)
        }) {
            return Err(ReviewError::DatabaseDamaged);
        }
        book
    };
    Ok((connection, lock, book))
}
