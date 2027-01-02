//! Opens SQLite only on temporary copies supplied by the app. The connection and its copy are
//! released together.

use std::fs::File;
use std::io;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::Candidate;
use crate::Error;
use crate::fs::read_scope;
use crate::sources::text::{self, FileStamp};

/// The app copies the verified regular files (the database and its WAL if present) into its own
/// directory and returns the copy's path and a cleanup handle.
pub trait SessionCloner: Send + Sync {
    /// Explains the failure if the original database can't be copied. Dropping the returned value
    /// cleans up this copy and its sidecar files.
    fn copy(
        &self,
        main: &File,
        wal: Option<&File>,
    ) -> Result<Box<dyn AsRef<Path> + Send>, SessionError>;
}

/// Errors when listing or refreshing sessions, which may require a fresh database copy.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("unknown setup or session format")]
    UnknownSetup,
    #[error("this session is no longer on disk")]
    SessionGone,
    #[error(transparent)]
    Read(#[from] Error),
    #[error("cannot copy session database: {0}")]
    Copy(#[from] io::Error),
    #[error("session database is busy or cannot be opened")]
    Busy,
    #[error("session database exceeds the 1 GB full-copy limit")]
    TooLarge,
    #[error("unrecognized session records")]
    Records,
}

impl From<rusqlite::Error> for SessionError {
    /// SQLite errors can contain an entire record, so the interface identifies only the operation
    /// that failed.
    fn from(_: rusqlite::Error) -> Self {
        Self::Records
    }
}

/// Databases available for project discovery during one scan. The report sent to the client
/// excludes both the database cloner and read restrictions.
pub(crate) struct ProjectDatabases<'a> {
    pub cloner: Option<&'a dyn SessionCloner>,
    pub restricted: &'a mut bool,
}

impl ProjectDatabases<'_> {
    /// Runs the query only while the copy exists. Skips missing files. If copying or querying
    /// fails, keeps other sources and flags the read as restricted.
    pub(crate) fn read<T>(
        &mut self,
        home: &Path,
        relative: &str,
        query: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Option<T> {
        let cloner = self.cloner?;
        let home = crate::fs::paths::real_dir(home)?;
        let path = home.join(relative);
        if crate::fs::paths::missing(&path) {
            return None;
        }
        // As with ordinary project records, reject paths inside the configuration directory that
        // redirect elsewhere.
        if crate::fs::paths::real_file(&path).as_ref() != Some(&path) {
            *self.restricted = true;
            return None;
        }
        let result = Opened::new(&path, cloner).and_then(|db| Ok(query(&db.conn)?));
        *self.restricted |= result.is_err();
        result.ok()
    }
}

/// The session title, row count, and last update time from one copy. Records still being generated
/// can change in place.
pub(crate) struct Revision {
    pub count: u64,
    pub updated: i64,
    pub title: Option<String>,
}

/// Each tool handles its own schema, ordering, and conversion of rows to text the decoder
/// understands.
pub(crate) trait Database: Sync {
    /// Returns the ID, project, parent session, and title of each session.
    fn list(&self, db: &Connection, path: &Path) -> rusqlite::Result<Vec<Candidate>>;
    /// Verifies the session against the listed ID and project, then checks for changes since the
    /// last read.
    fn revision(&self, db: &Connection, found: &Candidate) -> rusqlite::Result<Revision>;
    /// Passes records to the callback in order until it returns false. Each record's key is unique
    /// within this copy.
    fn visit(
        &self,
        db: &Connection,
        id: &str,
        each: &mut dyn FnMut(i64, &str) -> bool,
    ) -> rusqlite::Result<()>;
    /// Passes a few messages containing a model or branch to the callback, newest first, until it
    /// returns false. The list uses them to show the latest information.
    fn recent(
        &self,
        db: &Connection,
        id: &str,
        each: &mut dyn FnMut(&str) -> bool,
    ) -> rusqlite::Result<()>;
    /// Retrieves the same record again by session ID and row key.
    fn one(&self, db: &Connection, id: &str, key: i64) -> rusqlite::Result<String>;
}

/// File identities, sizes, and timestamps for the original database and its optional WAL.
#[derive(PartialEq, Eq)]
pub(super) struct Version {
    main: FileStamp,
    wal: Option<FileStamp>,
}

/// The cloner receives only files opened against the current mount table. A missing WAL must be
/// distinguished from a WAL that can't be read for lack of permission.
struct Original {
    main: File,
    wal: Option<File>,
    version: Version,
}

impl Original {
    /// Opens the WAL and main database from the same physical directory. Rejects a WAL that points
    /// elsewhere.
    fn open(path: &Path) -> io::Result<Self> {
        let (main, stamp) =
            text::opened(path).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        let mut name = stamp.real.as_os_str().to_owned();
        name.push("-wal");
        let path = Path::new(&name);
        let wal = match read_scope::open_regular(path) {
            Ok(file) => Some(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let wal_stamp = wal
            .as_ref()
            .map(|file| FileStamp::from_file(path.to_owned(), file))
            .transpose()?;
        Ok(Self {
            main,
            wal,
            version: Version {
                main: stamp,
                wal: wal_stamp,
            },
        })
    }
}

impl Version {
    /// Allows reuse of row numbers and timestamps only when the same main database is updated in
    /// place.
    pub(super) fn same_main(&self, other: &Self) -> bool {
        self.main.same_object(&other.main)
    }

    /// Checks both file versions, including whether the WAL appeared or disappeared.
    pub(super) fn current(&self, path: &Path) -> bool {
        Original::open(path).is_ok_and(|found| found.version == *self)
    }
}

/// Fields drop in declaration order so the connection closes before directory cleanup.
pub(super) struct Opened {
    pub conn: Connection,
    _copy: Box<dyn AsRef<Path> + Send>,
    pub version: Version,
}

const ATTEMPTS: usize = 3;

impl Opened {
    /// Returns the copy path so the caller can recheck its volume before reading by position.
    pub(super) fn copy_path(&self) -> &Path {
        self._copy.as_ref().as_ref()
    }

    /// Retries when the database is being written or has just rotated. Makes a fresh copy if the
    /// first read of the copy fails.
    pub(super) fn new(path: &Path, cloner: &dyn SessionCloner) -> Result<Self, SessionError> {
        for _ in 0..ATTEMPTS {
            let original = Original::open(path)?;
            let copy = cloner.copy(&original.main, original.wal.as_ref());
            if !original.version.current(path) {
                continue;
            }
            let copy = copy?;
            let cloned = copy.as_ref().as_ref();
            let Some(stamp) = text::stamp(cloned) else {
                continue;
            };
            if stamp.identity() == original.version.main.identity() {
                return Err(SessionError::Records);
            }
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW;
            let Ok(conn) = Connection::open_with_flags(&stamp.real, flags) else {
                continue;
            };
            if conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA query_only=ON; SELECT count(*) FROM sqlite_schema;").is_err() {
                continue;
            }
            return Ok(Self {
                conn,
                _copy: copy,
                version: original.version,
            });
        }
        Err(SessionError::Busy)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/database.rs"]
mod tests;
