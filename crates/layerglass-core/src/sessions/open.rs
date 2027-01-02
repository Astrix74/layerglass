//! An open session keeps its index and read position so it can pick up where it left off when the
//! file grows.

/// Loaded rules and full text retrieved by location.
mod content;
/// Facts, hooks, and inline results for a step.
mod details;
/// Searches visible text in the timeline.
mod search;
/// Read positions and database copies.
mod source;
/// The session summary, timeline, and changed files.
mod timeline;

use super::SessionError;
use super::database::Opened;
use source::Records;
pub(super) use source::Source;

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use super::index::{Index, Turn};
use super::lines::{self, Line};
use super::{Candidate, Decoder, Place, SessionFormat, Span};
use crate::fs::paths;
use crate::sources::text;
use crate::{Error, Roots};

/// A session. It has no content until `read`.
pub struct Session {
    id: String,
    /// Shares the ID, directory, and record header with the list.
    found: Arc<Candidate>,
    format: &'static dyn SessionFormat,
    roots: Roots,
    place: Place,
    child: bool,
    /// Maps each subagent session's tool-assigned ID to its ID in the session list.
    children: HashMap<String, String>,
    decoder: Box<dyn Decoder>,
    pub(super) index: Index,
    /// The read position and the file it refers to.
    source: Source,
    /// Whether the reader has reached the end of the file.
    complete: bool,
    /// The number of times reading has restarted from the beginning. After a rewrite, the same
    /// position can hold different content.
    restarts: u32,
    /// Recent activity from the end of the file when only the beginning has been read.
    ending: Ending,
}

/// Recent session information for the list while the read is incomplete.
#[derive(Default)]
struct Ending {
    last: Option<i64>,
    version: Option<String>,
    branch: Option<String>,
    model: Option<Box<str>>,
    /// An unread section in the middle may contain a change from the initial model.
    gap: bool,
}

impl From<Index> for Ending {
    /// Uses the model specified in the latest request if the model change may have occurred earlier
    /// in the log.
    fn from(index: Index) -> Self {
        Self {
            last: index.last,
            version: index.version,
            branch: index.branch,
            model: index.model.or(index.requested),
            gap: false,
        }
    }
}

impl Ending {
    /// Fills missing fields from an earlier section.
    fn or(self, earlier: Self) -> Self {
        Self {
            last: self.last.max(earlier.last),
            version: self.version.or(earlier.version),
            branch: self.branch.or(earlier.branch),
            model: self.model.or(earlier.model),
            gap: self.gap,
        }
    }
}

impl Session {
    /// Registers a session without opening the file.
    pub(super) fn new(
        id: String,
        format: &'static dyn SessionFormat,
        roots: &Roots,
        place: &Place,
        found: Arc<Candidate>,
        children: HashMap<String, String>,
        source: Source,
    ) -> Self {
        let child = found.parent.is_some();
        Self {
            id,
            format,
            roots: roots.clone(),
            place: place.clone(),
            child,
            children,
            decoder: format.decoder(child),
            index: Index::default(),
            source,
            complete: false,
            restarts: 0,
            ending: Ending {
                last: found.updated,
                ..Ending::default()
            },
            found,
        }
    }

    /// The previous subagent counts remain valid if the file's identity, length, and modification
    /// time are unchanged.
    pub(super) fn is_current(&self) -> bool {
        self.complete && self.source.current(&self.found.path)
    }

    /// Reads up to `limit` bytes from the start for the first user message or delegated task,
    /// skipping notices and agent mail. Checks recent records separately for list metadata.
    pub(super) fn read_start(
        &mut self,
        limit: u64,
        db: Option<&Opened>,
    ) -> Result<(), SessionError> {
        if let Some(db) = db {
            return self.start_rows(db, limit);
        }
        self.read_until(limit, |index| {
            index.turns.last().is_some_and(Turn::names_session)
        })?;
        if !self.complete {
            self.read_tail()?;
        }
        Ok(())
    }

    /// The list uses the last activity time, latest name, model, and branch from the log. A copied
    /// or restored file's modification time can differ from the session time.
    fn read_tail(&mut self) -> Result<(), Error> {
        let Records::File(file) = self.reopened()? else {
            return Err(self.unreadable());
        };
        let end = self.source.size();
        let start = lines::tail_start(&file, end, 0).map_err(|_| self.unreadable())?;
        let window = end.saturating_sub(lines::ENDING as u64);
        let mut title = None;
        let mut ending = Ending::from(self.decoded(&file, start, end, |line, at| {
            if matches!(at, Span::Line { at, .. } if at >= window)
                && let Some(name) = self.format.saved_title(line)
            {
                title = Some(name);
            }
        })?);
        let floor = end.saturating_sub(lines::BACK);
        let mut from = start;
        while ending.model.is_none() && from > self.source.position() {
            let before = lines::tail_start(&file, from, floor).map_err(|_| self.unreadable())?;
            if before >= from {
                break;
            }
            ending = ending.or(self.decoded(&file, before, from, |_, _| {})?.into());
            from = before;
        }
        ending.gap = from > self.source.position();
        if title.is_some() {
            self.index.title = title;
        }
        ending.last = ending.last.max(self.ending.last);
        self.ending = ending;
        Ok(())
    }

    /// Decodes a section of the file in isolation. The `each` callback sees each raw line first.
    fn decoded(
        &self,
        file: &File,
        from: u64,
        to: u64,
        mut each: impl FnMut(&str, Span),
    ) -> Result<Index, Error> {
        let (mut decoder, mut index) = (self.format.decoder(self.child), Index::default());
        index.info.native_id.clone_from(&self.index.info.native_id);
        lines::read(file, from, to, |line| {
            if let Line::Text(line, at) = line {
                each(line, at);
                decoder.line(line, at, &mut index);
            }
            true
        })
        .map_err(|_| self.unreadable())?;
        Ok(index)
    }

    /// Resumes file reads unless replacement, truncation, or a changed fingerprint requires a
    /// restart. Refreshes database sessions from a copy. A canceled file read can resume on the
    /// next call.
    pub fn read(&mut self, stopped: &dyn Fn() -> bool) -> Result<(), SessionError> {
        let result = self.read_records(stopped);
        let missing = matches!(result, Err(SessionError::SessionGone))
            || (result.is_err() && paths::missing(&self.found.path));
        let visible = self.complete || !self.index.turns.is_empty();
        if missing || (result.is_ok() && visible && !self.found.matches(&self.index)) {
            self.source.discard();
            self.complete = false;
            self.index = Index::default();
            self.decoder = self.format.decoder(self.child);
            return Err(SessionError::SessionGone);
        }
        result
    }

    /// Verifies the project association stored outside the body before reading from the registered
    /// source.
    fn read_records(&mut self, stopped: &dyn Fn() -> bool) -> Result<(), SessionError> {
        if let Some(confirm) = &self.found.confirm {
            confirm(&self.found)?;
        }
        if matches!(self.source, Source::Rows(_)) {
            return self.read_rows(stopped);
        }
        Ok(self.read_until(u64::MAX, |_| stopped())?)
    }

    /// Resumes at the previous position and stops when `enough` returns `true` or after reading
    /// `limit` bytes.
    fn read_until(&mut self, limit: u64, enough: impl Fn(&Index) -> bool) -> Result<(), Error> {
        let (file, stamp) = text::opened(&self.found.path).map_err(|_| self.unreadable())?;
        let from = if let Some(position) = self
            .source
            .resume(&file, &stamp)
            .map_err(|_| self.unreadable())?
        {
            position
        } else {
            self.decoder = self.format.decoder(self.child);
            self.index = Index::default();
            self.restarts += 1;
            0
        };
        let end = stamp.size.min(from.saturating_add(limit));
        let (decoder, index) = (&mut self.decoder, &mut self.index);
        let mut finished = true;
        let position = lines::read(&file, from, end, |line| {
            match line {
                Line::Text(line, at) => decoder.line(line, at, index),
                Line::Damaged => index.damaged += 1,
            }
            finished = !enough(index);
            finished
        })
        .map_err(|_| Error::NotText {
            path: self.roots.display(&self.found.path),
        })?;
        self.complete = finished && end == stamp.size;
        let fingerprint = lines::fingerprint(&file, position).map_err(|_| self.unreadable())?;
        self.source = Source::File {
            stamp,
            position,
            fingerprint,
        };
        Ok(())
    }

    /// The file is missing, inaccessible, or on another machine.
    fn unreadable(&self) -> Error {
        Error::NotText {
            path: self.roots.display(&self.found.path),
        }
    }

    /// Indicates that a complete read found no messages. Tools sometimes leave files containing
    /// only metadata.
    pub(super) fn is_empty(&self) -> bool {
        self.complete && self.index.turns.is_empty()
    }

    /// The folder where the session ran. Available once the reader reaches the record that
    /// specifies it.
    pub fn folder(&self) -> Option<&Path> {
        self.index
            .folder
            .as_ref()
            .or(self.found.folder.as_ref())
            .map(Path::new)
    }

    /// Uses the first message that describes the task when the tool hasn't saved a title.
    pub(super) fn purpose(&self) -> Option<&str> {
        let turn = self.index.turns.iter().find(|turn| turn.names_session())?;
        Some(&turn.text)
    }

    /// Identifies Layerglass tasks from the user's first message even if the tool stores a separate
    /// session title.
    pub(super) fn first_words(&self) -> Option<&str> {
        self.index
            .turns
            .iter()
            .find(|turn| turn.speaker.is_user() && !turn.text.is_empty())
            .map(|turn| &*turn.text)
    }
}
