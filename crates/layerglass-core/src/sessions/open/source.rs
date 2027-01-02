//! Resumes file reads by byte offset. For database sessions, rebuilds the session index when the
//! session version changes. Always reads the body from the source used to build the index.

use std::collections::HashMap;
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::path::Path;
use std::sync::Arc;

use rusqlite::OptionalExtension;

use super::{Ending, Session};
use crate::sessions::database::{Database, Opened, Revision};
use crate::sessions::{Index, SessionCloner, SessionError, Span, index::Turn, lines};
use crate::sources::text::{self, FileStamp};
use crate::{Error, local_path};

/// The session's read position and the copy used for expansion and search.
#[derive(Default)]
pub(in crate::sessions) enum Source {
    #[default]
    New,
    File {
        position: u64,
        fingerprint: u64,
        stamp: FileStamp,
    },
    Rows(Box<Rows>),
}

/// Checks the original database and WAL on each refresh. Replaces the active copy only if this
/// session has changed.
pub(in crate::sessions) struct Rows {
    query: &'static dyn Database,
    cloner: Arc<dyn SessionCloner>,
    opened: Option<Opened>,
    revision: Option<Revision>,
    bytes: u64,
    /// A hash of each row's content. Tools can rewrite database rows in place, so row IDs alone
    /// can't reveal changes.
    contents: HashMap<i64, u64>,
}

/// The file or connection used to read the body at a given location.
pub(super) enum Records<'a> {
    File(File),
    Rows(&'a Rows, &'a str),
}

impl Records<'_> {
    /// Returns the original text at the indexed location.
    pub(super) fn one(&self, span: Span) -> Option<String> {
        match (self, span) {
            (Self::File(file), _) => lines::one(file, span).ok(),
            (Self::Rows(rows, id), Span::Row(key)) => {
                rows.query.one(&rows.opened.as_ref()?.conn, id, key).ok()
            }
            _ => None,
        }
    }
}

impl Source {
    /// For databases, uses the title from the latest complete read. If the title was deleted, the
    /// caller falls back to the first message.
    pub(super) fn title<'a>(&'a self, listed: Option<&'a str>) -> Option<&'a str> {
        if let Self::Rows(rows) = self
            && let Some(revision) = &rows.revision
        {
            return revision.title.as_deref().filter(|s| !s.is_empty());
        }
        listed
    }

    /// When the same file grows, first verifies that the beginning and end of the previous content
    /// remain in place.
    pub(super) fn resume(&self, file: &File, stamp: &FileStamp) -> std::io::Result<Option<u64>> {
        let Self::File {
            position,
            fingerprint,
            stamp: old,
        } = self
        else {
            return Ok(None);
        };
        if old == stamp
            || (old.same_object(stamp)
                && stamp.size > old.size
                && lines::fingerprint(file, *position)? == *fingerprint)
        {
            return Ok(Some(*position));
        }
        Ok(None)
    }

    /// Registers a database source and waits until the session is read to obtain a copy.
    pub(in crate::sessions) fn rows(
        query: &'static dyn Database,
        cloner: Arc<dyn SessionCloner>,
    ) -> Self {
        Self::Rows(Box::new(Rows {
            query,
            cloner,
            opened: None,
            revision: None,
            bytes: 0,
            contents: HashMap::new(),
        }))
    }

    /// Discards index positions and the copy when the session identity no longer matches. The
    /// original session can be read again if restored.
    pub(super) fn discard(&mut self) {
        if let Self::Rows(rows) = self {
            rows.opened = None;
            rows.revision = None;
            rows.bytes = 0;
            rows.contents.clear();
        } else {
            *self = Self::New;
        }
    }

    /// Identifies the current contents of this database row. Files are append-only in normal use. A
    /// rewrite triggers a full reread, so files need no line-by-line comparison.
    pub(super) fn version(&self, at: Span) -> Option<u64> {
        match (self, at) {
            (Self::Rows(rows), Span::Row(key)) => rows.contents.get(&key).copied(),
            _ => None,
        }
    }

    /// Total log size. For database sessions, available only after a complete read.
    pub(super) fn whole(&self, complete: bool) -> Option<u64> {
        (complete || matches!(self, Self::File { .. })).then(|| self.size())
    }

    /// How far the reader has progressed from the start of the file.
    pub(super) fn position(&self) -> u64 {
        match self {
            Self::File { position, .. } => *position,
            _ => 0,
        }
    }

    /// The size of the file already read or the byte count of this session's records.
    pub(super) fn size(&self) -> u64 {
        match self {
            Self::New => 0,
            Self::File { stamp, .. } => stamp.size,
            Self::Rows(rows) => rows.bytes,
        }
    }

    /// Indicates whether the source version from the last complete read is still valid.
    pub(super) fn current(&self, path: &Path) -> bool {
        match self {
            Self::New => false,
            Self::File { stamp, .. } => stamp.is_current(path),
            Self::Rows(rows) => rows
                .opened
                .as_ref()
                .is_some_and(|db| db.version.current(path)),
        }
    }
}

impl Session {
    /// Reads opening records and recent model and branch data from the list's shared copy. The list
    /// keeps the catalog title and releases the copy.
    pub(super) fn start_rows(&mut self, db: &Opened, limit: u64) -> Result<(), SessionError> {
        let Source::Rows(rows) = &mut self.source else {
            return Err(SessionError::Records);
        };
        let mut bytes = 0;
        rows.query
            .visit(&db.conn, &self.found.id, &mut |key, line| {
                bytes += line.len() as u64;
                if line.len() as u64 > lines::LONGEST {
                    self.index.damaged += 1;
                } else {
                    self.decoder.line(line, Span::Row(key), &mut self.index);
                }
                bytes < limit && !self.index.turns.last().is_some_and(Turn::names_session)
            })?;
        rows.bytes = bytes;
        let (mut model, mut branch) = (None, None);
        // Older databases may lack the required fields. Omit the model from the list in that case.
        let _ = rows.query.recent(&db.conn, &self.found.id, &mut |line| {
            let mut index = Index::default();
            let mut decoder = self.format.decoder(self.child);
            decoder.line(line, Span::Row(0), &mut index);
            model = model.take().or(index.model);
            branch = branch.take().or(index.branch);
            model.is_none() || branch.is_none()
        });
        self.ending = Ending {
            last: self.index.last.max(self.ending.last),
            branch,
            gap: model.is_none(),
            model,
            ..Ending::default()
        };
        Ok(())
    }

    /// The tool may have just finished generating an existing row. Checks the session's row count
    /// and last update time first and rebuilds the entire index if either changes.
    pub(super) fn read_rows(&mut self, stopped: &dyn Fn() -> bool) -> Result<(), SessionError> {
        let Source::Rows(rows) = &mut self.source else {
            return Err(SessionError::Records);
        };
        if self.complete
            && rows
                .opened
                .as_ref()
                .is_some_and(|db| db.version.current(&self.found.path))
        {
            return Ok(());
        }
        let db = Opened::new(&self.found.path, rows.cloner.as_ref())?;
        let revision = rows
            .query
            .revision(&db.conn, &self.found)
            .optional()?
            .ok_or(SessionError::SessionGone)?;
        if self.complete
            && let Some(known) = rows.opened.as_mut()
            && known.version.same_main(&db.version)
            && let Some(previous) = &rows.revision
            && previous.count == revision.count
            && previous.updated == revision.updated
        {
            known.version = db.version;
            rows.revision = Some(revision);
            return Ok(());
        }
        let mut index = Index::default();
        let mut decoder = self.format.decoder(self.child);
        let mut bytes = 0;
        let mut contents = HashMap::<_, DefaultHasher>::new();
        let mut cancelled = false;
        rows.query
            .visit(&db.conn, &self.found.id, &mut |key, line| {
                cancelled = stopped();
                if cancelled {
                    return false;
                }
                bytes += line.len() as u64;
                contents.entry(key).or_default().write(line.as_bytes());
                if line.len() as u64 > lines::LONGEST {
                    index.damaged += 1;
                } else {
                    decoder.line(line, Span::Row(key), &mut index);
                }
                true
            })?;
        self.complete = !cancelled;
        if !cancelled {
            self.index = index;
            rows.bytes = bytes;
            rows.contents = contents
                .into_iter()
                .map(|(key, hash)| (key, hash.finish()))
                .collect();
            rows.opened = Some(db);
            rows.revision = Some(revision);
        }
        Ok(())
    }

    /// Expansion and search use the same source. Rejects old positions if the file was replaced,
    /// truncated, or rewritten at the same length.
    pub(super) fn reopened(&self) -> Result<Records<'_>, Error> {
        match &self.source {
            Source::File { .. } => {
                let (file, stamp) =
                    text::opened(&self.found.path).map_err(|_| self.unreadable())?;
                if self
                    .source
                    .resume(&file, &stamp)
                    .map_err(|_| self.unreadable())?
                    .is_some()
                {
                    return Ok(Records::File(file));
                }
            }
            Source::Rows(rows) => {
                let db = rows.opened.as_ref().ok_or_else(|| self.unreadable())?;
                if local_path(db.copy_path()).is_ok() {
                    return Ok(Records::Rows(rows, &self.found.id));
                }
            }
            Source::New => {}
        }
        Err(Error::FileChanged {
            path: self.roots.display(&self.found.path),
        })
    }
}
