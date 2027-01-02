//! The API for Improve starts reviews, handles suggestions, shows and undoes changes, and
//! configures automatic reviews. `layerglass-review` runs the workflow. This layer checks the
//! window's authorization and resolves IDs from the UI to sessions, programs, and rules.

mod dialogue;
mod request;

use std::sync::Arc;

use layerglass_core::ReadScope;
use layerglass_core::agents::LoginMethod;
use layerglass_core::model::ToolId;
use layerglass_review::model::{
    ChangedFile, Conflicts, PendingCount, PlannedReview, Reach, ReviewPlace, ReviewState, Schedule,
    SessionProblem, Suggestion, UndoResult,
};
use layerglass_review::{Acceptance, Reading, ReviewError, ReviewListener, Reviews};

use crate::machine::Machine;
use crate::sessions::FoundSessions;
use crate::{Core, Snapshot};

/// Returns whether this tool can run reviews and make changes.
#[uniffi::export]
pub fn runs_reviews(tool: ToolId) -> bool {
    layerglass_core::runs_agent(tool)
}

/// Provides sign-in instructions for the tool when the user isn't signed in. The UI only displays a
/// hint.
#[uniffi::export]
pub fn agent_login(tool: ToolId) -> Option<LoginMethod> {
    layerglass_core::agent_login(tool)
}

/// The reason an operation couldn't start.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ImproveError {
    /// The tool has an unfinished review, discussion, or change.
    #[error("this tool still has unfinished work")]
    Busy,
    /// The selected sessions contain no user messages.
    #[error("the sessions have nothing the user said")]
    NothingToReview,
    /// Reading a session failed before the review could start.
    #[error("could not read a session: {problem:?}")]
    Session { problem: SessionProblem },
    /// No command-line program that can run in the background was found.
    #[error("no command-line program for this tool")]
    NoProgram,
    /// The suggestion, review, or session is gone, or the window's authorization has changed.
    #[error("no longer available")]
    Gone,
    #[error("database is damaged")]
    DatabaseDamaged,
    #[error("database version {version} is too new")]
    DatabaseTooNew { version: i64 },
    #[error("database lock failed: {detail}")]
    DatabaseLock { detail: String },
    /// The previous run left unverified changes. The user must first restore the originals or keep
    /// the changes.
    #[error("resolve the unfinished changes before retrying")]
    UndoFirst,
    /// The selected project or proposed file edits no longer match what the user saw.
    #[error("the suggestion has changed")]
    SuggestionChanged,
    #[error("file changed: {path}")]
    FileChanged { path: String },
    #[error("cannot undo {path}: {detail}")]
    CannotUndo { path: String, detail: String },
    #[error("invalid schedule")]
    InvalidSchedule,
    #[error("cannot save: {detail}")]
    CantSave { detail: String },
}

impl From<ReviewError> for ImproveError {
    /// Preserves the backend's reason and path so the window can explain the error in the user's
    /// language.
    fn from(error: ReviewError) -> Self {
        match error {
            ReviewError::Busy => Self::Busy,
            ReviewError::NothingToReview => Self::NothingToReview,
            ReviewError::Session(problem) => Self::Session { problem },
            ReviewError::NoProgram => Self::NoProgram,
            ReviewError::Unknown => Self::Gone,
            ReviewError::DatabaseDamaged => Self::DatabaseDamaged,
            ReviewError::DatabaseTooNew { version } => Self::DatabaseTooNew { version },
            ReviewError::DatabaseLock { detail } => Self::DatabaseLock { detail },
            ReviewError::UndoFirst => Self::UndoFirst,
            ReviewError::SuggestionChanged => Self::SuggestionChanged,
            ReviewError::FileChanged { path } => Self::FileChanged { path },
            ReviewError::CannotUndo { path, detail } => Self::CannotUndo { path, detail },
            ReviewError::InvalidSchedule => Self::InvalidSchedule,
            ReviewError::Store(detail) => Self::CantSave { detail },
        }
    }
}

/// Signals a change in progress, suggestions, or automatic review settings. The callback runs on a
/// background thread. The receiver fetches `Improve.state` again on notification.
#[uniffi::export(with_foreign)]
pub trait ImproveListener: Send + Sync {
    /// Prompts the window to query its own scope again.
    fn changed(&self);
}

/// Passes the Swift listener to the review workflow.
struct Listening(Arc<dyn ImproveListener>);

impl ReviewListener for Listening {
    /// Notifies the native window on the background callback thread.
    fn changed(&self) {
        self.0.changed();
    }
}

/// Reviews and suggestions shared across the app. The app holds this object so reviews continue
/// after a window closes. Releasing it cancels ongoing tasks.
#[derive(uniffi::Object)]
pub struct Improve {
    reviews: Arc<Reviews>,
    machine: Arc<Machine>,
}

#[uniffi::export]
impl Core {
    /// Opens saved suggestions. A single app-level object holds the instance and shares it with
    /// every window.
    pub fn improve(&self) -> Result<Arc<Improve>, ImproveError> {
        let machine = Arc::clone(&self.machine);
        let reading = Reading {
            roots: machine.roots.clone(),
            scope: Arc::new(move || machine.read_scope()),
        };
        let _scope = self.machine.read_scope();
        let folder = &self.machine.data_folder;
        let reviews = Reviews::open(folder, reading)?;
        Ok(Arc::new(Improve {
            reviews,
            machine: Arc::clone(&self.machine),
        }))
    }
}

#[uniffi::export]
impl Improve {
    /// Cancels tasks when the module closes, waits for the tool to exit, saves completed changes,
    /// and releases the database. Old handles in other windows can no longer submit work.
    pub fn stop(&self) {
        self.reviews.stop();
    }

    /// Sets the sole listener, replacing any previous one.
    pub fn listen(&self, listener: Arc<dyn ImproveListener>) {
        self.reviews.listen(Arc::new(Listening(listener)));
    }

    /// Counts queued tasks and canceled tasks whose processes are still exiting as unfinished work.
    pub fn busy(&self) -> bool {
        self.reviews.busy()
    }

    /// Returns what the UI should currently show for a scope.
    pub fn state(&self, place: ReviewPlace) -> ReviewState {
        self.reviews.state(&place)
    }

    /// Counts suggestions awaiting a decision for each setup, regardless of which tool or project
    /// the user is viewing.
    pub fn pending(&self) -> Vec<PendingCount> {
        self.reviews.pending()
    }

    /// Reviews the sessions in `found` whose IDs appear in `sessions` and returns the review ID.
    /// Callers run this off the main thread because reading all the sessions first may take several
    /// seconds.
    pub fn review(
        &self,
        snapshot: Arc<Snapshot>,
        found: Arc<FoundSessions>,
        place: ReviewPlace,
        sessions: Vec<String>,
    ) -> Result<String, ImproveError> {
        self.reviews.ensure_idle(&place)?;
        let request = self.request(&snapshot, &found, place, sessions, None)?;
        Ok(self.reviews.review(request)?)
    }

    /// Returns all scopes scheduled for review. Projects covered by This Mac don't get a separate
    /// review.
    pub fn planned(&self) -> Vec<PlannedReview> {
        self.reviews.planned()
    }

    /// Runs an automatic review. Selects updated sessions first, then lets the backend check them
    /// for new user input.
    pub fn review_planned(
        &self,
        snapshot: Arc<Snapshot>,
        plan: PlannedReview,
    ) -> Result<Option<String>, ImproveError> {
        Ok(self.reviews.review_planned(&plan, |window| {
            self.reread(&snapshot, &plan.place, &[], Some(window))
        })?)
    }

    /// Retries the original sessions and review period. The outcome determines which failure
    /// messages remain visible.
    pub fn retry(&self, snapshot: Arc<Snapshot>, run: String) -> Result<String, ImproveError> {
        Ok(self.reviews.retry(&run, |old, window| {
            self.reread(&snapshot, &old.place, &old.sessions, window)
        })?)
    }

    /// Cancels a review or clears a finished one. Returns whether it stopped an unfinished review.
    pub fn dismiss(&self, run: String) -> bool {
        self.reviews.dismiss(&run)
    }

    /// Accepts a suggestion and starts applying it. The user can accept it again if the change
    /// fails.
    pub fn accept(
        &self,
        snapshot: Arc<Snapshot>,
        suggestion: Suggestion,
        reach: Reach,
    ) -> Result<(), ImproveError> {
        let shown = suggestion;
        let suggestion = self
            .reviews
            .suggestion(&shown.id)
            .ok_or(ImproveError::Gone)?;
        if shown.drafts.last() != suggestion.drafts.last() {
            return Err(ImproveError::SuggestionChanged);
        }
        let setup = &suggestion.setup;
        let project = match reach {
            Reach::Project => Some(suggestion.project.as_ref().ok_or(ImproveError::Gone)?),
            Reach::Global => None,
        }
        .map(|project| project.id.as_str());
        let (agent, folder, own_files) = self.read(&snapshot, |scan| {
            let agent = scan.agent(setup, project).ok_or(ReviewError::NoProgram)?;
            let folder = match project {
                Some(project) => scan
                    .project_folder(setup, project)
                    .ok_or(ReviewError::Unknown)?,
                None => agent.home.clone(),
            };
            Ok((agent, folder, scan.own_files(setup, project)))
        })?;
        Ok(self.reviews.accept(
            Acceptance {
                suggestion: suggestion.id,
                reach,
                agent,
                folder,
                own_files,
            },
            &shown,
        )?)
    }

    /// Stops an edit in progress. Changes already written remain listed and can still be undone.
    pub fn stop_change(&self, suggestion: String) {
        self.reviews.stop_change(&suggestion);
    }

    /// Rejects only the version the user sees so a new draft just saved in another window isn't
    /// lost.
    pub fn reject(
        &self,
        suggestion: String,
        revision: u32,
        reach: Reach,
    ) -> Result<(), ImproveError> {
        Ok(self.reviews.reject(&suggestion, revision, reach)?)
    }

    /// Reopens a rejected suggestion or one that failed to apply so the user can decide again.
    /// Returns the ID after merging.
    pub fn reopen(&self, suggestion: String) -> Result<String, ImproveError> {
        Ok(self.reviews.reopen(&suggestion)?)
    }

    /// Lists files changed after the user accepted this suggestion. Callers run this off the main
    /// thread because it reads from disk.
    pub fn changes(&self, suggestion: String) -> Result<Vec<ChangedFile>, ImproveError> {
        let _scope = self.machine.read_scope();
        Ok(self.reviews.changes(&suggestion)?)
    }

    /// Returns the ID of the suggestion restored to the list after a successful undo. If
    /// confirmation is needed, returns the conflicts, a confirmation token, and the number of other
    /// files safe to undo.
    pub fn undo(
        &self,
        suggestion: String,
        conflicts: Conflicts,
    ) -> Result<UndoResult, ImproveError> {
        let _scope = self.machine.read_scope();
        Ok(self.reviews.undo(&suggestion, conflicts)?)
    }

    /// Enables, reschedules, or disables automatic reviews for a scope.
    pub fn set_schedule(
        &self,
        place: ReviewPlace,
        schedule: Option<Schedule>,
        client: Option<String>,
    ) -> Result<(), ImproveError> {
        Ok(self.reviews.set_schedule(&place, schedule, client)?)
    }
}

impl Improve {
    /// Reads the configuration once if the snapshot's authorization is still valid.
    fn read<T>(
        &self,
        snapshot: &Snapshot,
        read: impl FnOnce(&layerglass_core::Scan) -> Result<T, ReviewError>,
    ) -> Result<T, ReviewError> {
        self.reviews.ensure_open()?;
        if !snapshot.active() {
            return Err(ReviewError::Unknown);
        }
        let _scope: ReadScope = self.machine.read_scope();
        let result = read(&snapshot.scan)?;
        snapshot
            .active()
            .then_some(result)
            .ok_or(ReviewError::Unknown)
    }
}

#[cfg(test)]
#[path = "../tests/unit/improve.rs"]
mod tests;
