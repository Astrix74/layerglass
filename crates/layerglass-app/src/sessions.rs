//! The sessions page uses this API to list sessions for a setup, open one, and read steps and text
//! on demand.
//!
//! Each open session has its own handle that remains usable after a configuration refresh. Old
//! handles stop returning content when the window is deactivated, the client changes, or a folder
//! is removed.

/// Shares private copies between project scans and session reads.
mod copies;

pub(crate) use copies::Copies;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use layerglass_core::model::{
    SessionDetail, SessionMatch, SessionStep, SessionSummary, StepDetails, StepFilter, StepPart,
    StepPreview, ToolId,
};
use layerglass_core::{ReadScope, Session, SessionError, SessionList};

use crate::{LayerglassError, MountedVolumes, Snapshot};

impl From<SessionError> for LayerglassError {
    /// Passes distinct session read errors to the UI for translation. Includes the original system
    /// message only for copy failures.
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::UnknownSetup => Self::NotScanned,
            SessionError::SessionGone => Self::SessionGone,
            SessionError::Read(reason) => reason.into(),
            SessionError::Busy => Self::SessionDatabaseBusy,
            SessionError::TooLarge => Self::SessionDatabaseTooLarge,
            SessionError::Records => Self::SessionRecordsUnreadable,
            SessionError::Copy(reason) => Self::SessionCopyFailed {
                detail: reason.to_string(),
            },
        }
    }
}

/// Returns whether Layerglass can read sessions for this tool.
#[uniffi::export]
pub fn reads_sessions(tool: ToolId) -> bool {
    layerglass_core::reads_sessions(tool)
}

/// A cancellation token for one session read. When the user leaves the page, the UI calls `cancel`
/// and the read in progress stops.
#[derive(uniffi::Object, Default)]
pub struct SessionReading {
    cancelled: AtomicBool,
}

#[uniffi::export]
impl SessionReading {
    /// Creates a fresh token for each read.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Stops the read.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// The window's read permit from the snapshot used to list sessions.
#[derive(Clone)]
struct Permit {
    generation: u64,
    access: Arc<AtomicU64>,
    retired: Arc<AtomicBool>,
    volumes: Arc<dyn MountedVolumes>,
}

impl Permit {
    /// Checks whether the window still has the same authorization it had when it listed sessions.
    fn valid(&self) -> bool {
        self.access.load(Ordering::Acquire) == self.generation
            && !self.retired.load(Ordering::Acquire)
    }

    /// Reads once if authorization is valid and checks again after the read.
    fn read<T>(
        &self,
        read: impl FnOnce() -> Result<T, LayerglassError>,
    ) -> Result<T, LayerglassError> {
        if !self.valid() {
            return Err(LayerglassError::NotScanned);
        }
        let _scope = ReadScope::start_with(|| self.volumes.volumes());
        let value = read()?;
        self.valid()
            .then_some(value)
            .ok_or(LayerglassError::NotScanned)
    }

    /// Returns whether the user canceled or authorization expired.
    fn stopped(&self, reading: &SessionReading) -> bool {
        reading.cancelled.load(Ordering::Relaxed) || !self.valid()
    }
}

/// The sessions found in one search. The UI opens sessions by ID from this list. File locations
/// stay in Rust.
#[derive(uniffi::Object)]
pub struct FoundSessions {
    list: Arc<SessionList>,
    rows: Vec<SessionSummary>,
    permit: Permit,
}

#[uniffi::export]
impl Snapshot {
    /// Lists sessions for setup ID `setup`, most recently used first. `project` is a project ID.
    /// Omitting it includes all projects. Tools without session reading support return an empty
    /// list, so callers check `reads_sessions` first.
    pub fn sessions(
        &self,
        setup: String,
        project: Option<String>,
        reading: Arc<SessionReading>,
    ) -> Result<Arc<FoundSessions>, LayerglassError> {
        let permit = Permit {
            generation: self.generation,
            access: Arc::clone(&self.access),
            retired: Arc::clone(&self.retired),
            volumes: Arc::clone(&self.volumes),
        };
        permit.read(|| {
            let (list, rows) = self.scan.sessions(
                &setup,
                project.as_deref(),
                Arc::new(copies::Copies(self.data_folder.clone())),
                &|| permit.stopped(&reading),
            )?;
            Ok(Arc::new(FoundSessions {
                list: Arc::new(list),
                rows,
                permit: permit.clone(),
            }))
        })
    }
}

#[uniffi::export]
impl FoundSessions {
    /// Returns every row in the list before counts are available.
    pub fn rows(&self) -> Vec<SessionSummary> {
        self.rows.clone()
    }

    /// Checks whether this list is still usable. Switching the tool's client or removing a folder
    /// requires a new list from a fresh snapshot.
    pub fn usable(&self) -> bool {
        self.permit.valid()
    }

    /// Opens a session by ID, including a subagent session. Doesn't read the file yet.
    pub fn open(&self, id: String) -> Option<Arc<OpenSession>> {
        Some(Arc::new(OpenSession {
            session: Mutex::new(self.list.open(&id)?),
            list: Arc::clone(&self.list),
            permit: self.permit.clone(),
        }))
    }
}

impl FoundSessions {
    /// Reads an entire session for review. Preserves the session's own error if reading fails and
    /// discards the result if authorization expires.
    pub(crate) fn read_whole(
        &self,
        id: &str,
        reading: &SessionReading,
    ) -> Result<Session, LayerglassError> {
        self.permit.read(|| {
            let mut session = self.list.open(id).ok_or(LayerglassError::NotScanned)?;
            session.read(&|| self.permit.stopped(reading))?;
            if self.permit.stopped(reading) {
                return Err(LayerglassError::NotScanned);
            }
            Ok(session)
        })
    }
}

/// An open session. Callers start with `read`, then fetch steps by turn and load the text only when
/// a step expands.
#[derive(uniffi::Object)]
pub struct OpenSession {
    session: Mutex<Session>,
    list: Arc<SessionList>,
    permit: Permit,
}

/// Gets the timeline and indexed user message revisions under the same lock. Revisions are stored
/// by turn number and reflect the messages used for review, excluding selections quoted in
/// annotations.
#[derive(uniffi::Record)]
pub struct SessionUpdate {
    pub detail: SessionDetail,
    pub message_versions: std::collections::HashMap<u32, u64>,
}

#[uniffi::export]
impl OpenSession {
    /// Reads the session and returns `None` on cancellation. Resumes file reads when the source
    /// still matches. Database sessions may need a fresh copy and index.
    pub fn read(
        &self,
        reading: Arc<SessionReading>,
    ) -> Result<Option<SessionUpdate>, LayerglassError> {
        self.permit.read(|| {
            let mut session = self.session();
            session.read(&|| self.permit.stopped(&reading))?;
            let summary = session.summary();
            if summary.counts.is_none() {
                return Ok(None);
            }
            let subagents = self
                .list
                .read_subagents(session.id(), &|| self.permit.stopped(&reading));
            if self.permit.stopped(&reading) {
                return Ok(None);
            }
            let detail = SessionDetail {
                turns: session.turns(),
                files: session.files(),
                rules: session.rules(),
                subagents,
                info: session.info(),
                unknown_records: session.unknown().values().sum(),
                damaged_records: session.damaged(),
                summary,
            };
            let message_versions = session
                .review_inputs()
                .map(|(turn, _, version)| (turn, version))
                .collect();
            Ok(Some(SessionUpdate {
                detail,
                message_versions,
            }))
        })
    }

    /// Returns up to `limit` steps matching `filter` in turn `turn`, starting at offset `from`.
    pub fn steps(&self, turn: u32, filter: StepFilter, from: u32, limit: u32) -> Vec<SessionStep> {
        self.permit
            .read(|| Ok(self.session().steps(turn, filter, from, limit)))
            .unwrap_or_default()
    }

    /// Returns every step that changed the file at index `file`.
    pub fn file_steps(&self, file: u32) -> Vec<SessionStep> {
        self.permit
            .read(|| Ok(self.session().file_steps(file)))
            .unwrap_or_default()
    }

    /// Checks the indexed message revision by turn number before reading the exact words. Turns
    /// with no review input have no message revision.
    pub fn words(
        &self,
        turn: u32,
        revision: Option<u64>,
    ) -> Result<Option<StepPart>, LayerglassError> {
        self.permit.read(|| {
            let session = self.session();
            let current = session
                .review_inputs()
                .find(|(number, _, _)| *number == turn)
                .map(|(_, _, version)| version);
            if current != revision {
                return Ok(None);
            }
            Ok(Some(session.message(turn)?))
        })
    }

    /// Checks the indexed turn number, step ID, and revision before reading either the opening
    /// excerpt or the full text. The timeline can't be replaced during the check and read.
    pub fn parts(
        &self,
        step: SessionStep,
        whole: bool,
    ) -> Result<Option<Vec<StepPart>>, LayerglassError> {
        self.permit.read(|| {
            let session = self.session();
            // Step IDs span the whole session. Page offsets start at the first step in this turn.
            let at = |offset| session.steps(step.turn, StepFilter::All, offset, 1).pop();
            let Some(offset) = at(0).and_then(|first| step.number.checked_sub(first.number)) else {
                return Ok(None);
            };
            if !at(offset).is_some_and(|current| {
                current.number == step.number && current.revision == step.revision
            }) {
                return Ok(None);
            }
            Ok(Some(session.parts(step.number, whole)?))
        })
    }

    /// When the user expands `step`, returns its metadata and the hooks it triggered. Excludes the
    /// step's text.
    pub fn details(&self, step: u32) -> Result<StepDetails, LayerglassError> {
        self.permit.read(|| Ok(self.session().details(step)?))
    }

    /// Returns results to show below the titles of these timeline steps. Omits results that can't
    /// be read.
    pub fn previews(&self, steps: Vec<u32>) -> Vec<StepPreview> {
        self.permit
            .read(|| Ok(self.session().previews(&steps)))
            .unwrap_or_default()
    }

    /// Finds turns containing `query` in user messages, titles of steps matching `filter`, or agent
    /// replies. Ignores case and returns no results after cancellation.
    pub fn search(
        &self,
        query: String,
        filter: StepFilter,
        reading: Arc<SessionReading>,
    ) -> Vec<SessionMatch> {
        let stopped = || self.permit.stopped(&reading);
        self.permit
            .read(|| Ok(self.session().search(&query, filter, &stopped)))
            .unwrap_or_default()
    }

    /// Returns the contents of the rule at index `rule` as loaded by the session.
    pub fn rule_text(&self, rule: u32) -> Result<StepPart, LayerglassError> {
        self.permit.read(|| Ok(self.session().rule_text(rule)?))
    }
}

impl OpenSession {
    /// Locks the session and recovers the existing state if a reader panicked.
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
