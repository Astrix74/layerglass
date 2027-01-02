//! Manages reviews, discussions about suggestions, and changes after acceptance. The entire app
//! shares one [`Reviews`] so all windows see the same progress and results.

mod background;
mod decisions;
mod dialogue;
mod drafts;
mod modification;
mod requests;
mod schedule;
mod state;
mod tasks;

use std::collections::HashMap;
use std::hash::RandomState;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use layerglass_core::agents::{Agent, Known};
use layerglass_core::{ReadScope, Roots, Session, mask};

use crate::model::{Reach, ReviewPlace, ReviewedSession};
use crate::store::{Entry, Store};
use crate::{change, run};
use background::{Background, Notices, Runner};
pub use dialogue::{DialogueRequest, DialogueTarget};
pub use drafts::DraftAction;

/// Errors from review operations. Background tasks report failures through their status.
#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    #[error("this tool still has unfinished work")]
    Busy,
    #[error("the sessions have nothing the user said")]
    NothingToReview,
    #[error("no such review or suggestion")]
    Unknown,
    #[error("could not read a session: {0:?}")]
    Session(crate::model::SessionProblem),
    #[error("no command-line program for this tool")]
    NoProgram,
    #[error("database is damaged")]
    DatabaseDamaged,
    #[error("database version {version} is too new")]
    DatabaseTooNew { version: i64 },
    #[error("database lock failed: {detail}")]
    DatabaseLock { detail: String },
    /// The user must restore or keep unverified changes from the previous run first.
    #[error("resolve the unfinished changes before retrying")]
    UndoFirst,
    #[error("the suggestion has changed")]
    SuggestionChanged,
    #[error("file changed: {path}")]
    FileChanged { path: String },
    #[error("cannot undo {path}: {detail}")]
    CannotUndo { path: String, detail: String },
    #[error("invalid schedule")]
    InvalidSchedule,
    /// The data file can't be read or written.
    #[error("could not save: {0}")]
    Store(String),
}

impl ReviewError {
    /// Background failures keep only the masked system message or file path. The interface explains
    /// each error.
    fn detail(&self) -> String {
        match self {
            Self::Store(detail)
            | Self::DatabaseLock { detail }
            | Self::CannotUndo { detail, .. } => mask(detail),
            Self::FileChanged { path } => mask(path),
            _ => String::new(),
        }
    }
}

/// What background threads need to read files.
#[derive(Clone)]
pub struct Reading {
    /// Used to abbreviate paths with a leading `~`.
    pub roots: Roots,
    /// Gets the current mount table for a batch of file reads. Without the table, the core refuses
    /// all reads.
    pub scope: Arc<dyn Fn() -> ReadScope + Send + Sync>,
}

/// Everything needed for one review. The caller has already checked authorization, so the review
/// doesn't consult the configuration again.
pub struct Request {
    pub place: ReviewPlace,
    pub agent: Agent,
    /// The actual directories of the projects containing the sessions, keyed by project ID.
    pub folders: HashMap<String, PathBuf>,
    /// The selected sessions, already read with `Session::read`.
    pub sessions: Vec<(ReviewedSession, Session)>,
    /// Existing rules, skills, and hooks in scope. For "This Mac", these include those from each
    /// session's project.
    pub known: Known,
    /// Files verified by the scan, grouped by project ID. Only registered entry points may link
    /// outside the project.
    pub own_files: HashMap<String, Vec<PathBuf>>,
    /// Whether a scheduled task started the review.
    pub automatic: bool,
}

/// Everything needed to accept a suggestion.
pub struct Acceptance {
    pub suggestion: String,
    pub reach: Reach,
    pub agent: Agent,
    /// The project's actual directory for a project change or the configuration directory for a
    /// global change.
    pub folder: PathBuf,
    /// Files to back up before editing, in addition to the files listed in the suggestion.
    pub own_files: Vec<PathBuf>,
}

/// Reports changes to progress, suggestions, or automatic review settings on a background thread.
/// The interface then fetches [`Reviews::state`] again.
pub trait ReviewListener: Send + Sync {
    /// Tells all windows to reread their own scopes.
    fn changed(&self);
}

/// Returns the current time in Unix milliseconds for reviews, result handling, and automatic
/// reviews.
pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// The Improve backend. Worker threads hold no reference to `Reviews`, so dropping the last handle
/// can cancel and join them.
pub struct Reviews {
    work: Arc<Background>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    notices: Notices,
    conflict_seed: RandomState,
}

impl Reviews {
    /// Opens the database and recovers records of files already changed when the previous run was
    /// interrupted.
    pub fn open(folder: &Path, reading: Reading) -> Result<Arc<Self>, ReviewError> {
        Self::with_runner(folder, reading, Arc::new(run::run))
    }

    /// Lets tests replace the runner while using the production store and task queue.
    fn with_runner(
        folder: &Path,
        reading: Reading,
        runner: Arc<Runner>,
    ) -> Result<Arc<Self>, ReviewError> {
        let _scope = (reading.scope)();
        let store = Store::open(folder)?;
        store.interrupt(now(), change::recover)?;
        let (notices, send) = Notices::new()?;
        let work = Arc::new(Background::new(store, reading, runner, send));
        Ok(Arc::new(Self {
            work,
            threads: Mutex::default(),
            notices,
            conflict_seed: RandomState::new(),
        }))
    }

    /// Checks the handle before a window reads sessions or configuration. Task registration checks
    /// it again.
    pub fn ensure_open(&self) -> Result<(), ReviewError> {
        self.work.accepting().map(|_| ())
    }

    /// Replaces the listener for progress notifications.
    pub fn listen(&self, listener: Arc<dyn ReviewListener>) {
        if self.ensure_open().is_ok() {
            self.notices.listen(listener);
        }
    }

    /// Stops accepting new work and cancels all reviews, discussions, and changes. Concurrent
    /// callers wait for the same tasks to finish saving and for the database to close.
    pub fn stop(&self) {
        self.work.active().shutdown();
        self.work.wake.notify_all();
        let mut threads = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
        for thread in threads.drain(..) {
            let _ = thread.join();
        }
        self.work.store.close();
    }

    /// Drops handles for finished threads and keeps the rest to join at exit.
    fn start(&self, job: impl FnOnce(Arc<Background>) + Send + 'static) -> Result<(), ReviewError> {
        let work = self.work.clone();
        let mut threads = self.threads.lock().unwrap_or_else(PoisonError::into_inner);
        threads.retain(|thread| !thread.is_finished());
        threads.push(std::thread::Builder::new().spawn(move || job(work))?);
        Ok(())
    }
}

impl crate::store::Book {
    /// Accepts operations only on suggestions visible in the interface.
    fn entry(&mut self, id: &str) -> Result<&mut Entry, ReviewError> {
        self.entries
            .get_mut(id)
            .filter(|e| e.visible)
            .map(Arc::make_mut)
            .ok_or(ReviewError::Unknown)
    }
}

impl Drop for Reviews {
    /// Cancels all running and queued tasks before waiting for the runner to terminate their
    /// process groups.
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "../tests/unit/reviews.rs"]
mod tests;
