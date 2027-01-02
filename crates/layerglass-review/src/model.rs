//! Types for suggestions, reviews, and changes that the interface displays directly. All text
//! already has secrets masked.

mod dialogue;
pub use dialogue::{DialogueTurn, DraftAuthor, DraftScope, SuggestionDraft, TurnStatus};

use layerglass_core::model::{FailureReason, StepKind, ToolId};
use serde::{Deserialize, Serialize};

/// The scope currently shown in the window, including the tool, its settings, and the project.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewPlace {
    pub tool: ToolId,
    /// The ID of the settings in use.
    pub setup: String,
    /// The project ID, or `None` when the scope is "This Mac".
    pub project: Option<String>,
}

/// The project in which the session ran.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewProject {
    /// The project ID used in the Configuration module's project list.
    pub id: String,
    pub name: String,
}

/// The latest successful review in this scope and the IDs of suggestions shown to the user when it
/// finished. Both lists are empty if the review found no issues.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LatestReview {
    pub id: String,
    /// Suggestions listed for the first time in this review.
    pub added: Vec<String>,
    /// Previously listed suggestions raised again in this review.
    pub updated: Vec<String>,
}

/// The content to display for a scope at this moment.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewState {
    /// Whether this tool has a review, discussion, or change queued, running, or cleaning up its
    /// processes.
    pub reviewing: bool,
    /// Ongoing reviews, failed reviews, and reviews that found no issues, newest first. Excludes
    /// successful reviews that produced suggestions.
    pub runs: Vec<ReviewRun>,
    /// Includes successful reviews even after they leave the page.
    pub latest: Option<LatestReview>,
    /// Suggestions in all states. Those awaiting a decision come first, with the most frequent
    /// issues first. The rest follow in order of most recent update.
    pub suggestions: Vec<Suggestion>,
    /// One entry for each suggestion above that has been applied.
    pub follow_ups: Vec<FollowUp>,
    /// The automatic review schedule for this scope.
    pub schedule: Option<Schedule>,
    /// For a project scope, the automatic review schedule for "This Mac" that already covers the
    /// project.
    pub covered: Option<Schedule>,
    /// Review progress for each session. Omits sessions that have never been reviewed.
    pub reviewed: Vec<ReviewedSpan>,
    /// Counts suggestions outside this scope that await the user's decision, grouped by tool and
    /// settings ID.
    pub elsewhere: Vec<PendingCount>,
}

/// Tracks what happens after a suggestion is applied. Project changes cover only that project.
/// Global changes cover all projects using the same settings.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FollowUp {
    /// The ID of the applied suggestion.
    pub suggestion: String,
    /// The number of sessions reviewed since the change that contain new messages.
    pub sessions: u32,
    /// Quotes from the user raising the same issue again, newest first.
    pub quotes: Vec<Quote>,
    /// The suggestion listed again because the issue recurred. This is `None` when automatic review
    /// has seen the issue only once and the suggestion is not yet listed.
    pub again: Option<FollowUpSuggestion>,
}

/// The relisted suggestion and its project, so the interface can switch scopes and open the
/// suggestion.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FollowUpSuggestion {
    pub id: String,
    pub open: bool,
    pub project: Option<ReviewProject>,
}

/// The number of suggestions awaiting the user's decision for a given tool and settings ID.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PendingCount {
    pub tool: ToolId,
    pub setup: String,
    pub count: u32,
}

/// Whether reviews cover every nonempty user message as of the latest read of a session.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewedSpan {
    /// The session ID in the session list.
    pub session: String,
    /// The session's last activity time in Unix milliseconds when all messages have been sent for
    /// review. Empty if any messages are missing or the time is unknown.
    pub through: Option<i64>,
}

/// An action the tool is performing, with secrets masked.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RunStep {
    pub kind: StepKind,
    /// The file, query, or command. May be empty.
    pub title: String,
}

/// An automatic review includes only user messages later than the previous review's cutoff and no
/// later than this read's upper bound. Retries use the same interval.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewWindow {
    pub after: i64,
    pub through: i64,
}

impl ReviewWindow {
    /// Session selection and material preparation use the same test.
    pub fn contains(self, time: Option<i64>) -> bool {
        time.is_some_and(|t| self.after < t && t <= self.through)
    }
}

/// A single review.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewRun {
    pub id: String,
    pub place: ReviewPlace,
    /// The start time in Unix milliseconds.
    pub started: i64,
    pub sessions: Vec<ReviewedSession>,
    /// Whether a scheduled task started the review.
    pub automatic: bool,
    /// The original interval for an automatic review, stored in the enclosing history record. Empty
    /// for manual reviews.
    #[serde(skip)]
    pub window: Option<ReviewWindow>,
    pub state: RunState,
}

/// Why session reading failed before the tool started. Automatic reviews save the reason in the run
/// record so the app can display it in the current language even after a restart.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionProblem {
    Gone,
    DatabaseBusy,
    DatabaseTooLarge,
    RecordsUnreadable,
    CopyFailed { detail: String },
    NotText { path: String },
    DirectoryUnavailable { path: String },
    FileChanged { path: String },
}

/// The current stage of a review.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum RunState {
    /// The current activity is available only while the review runs and is never saved.
    Running {
        #[serde(skip)]
        step: Option<RunStep>,
    },
    /// The review succeeded. The interface hides the run status when there are suggestions and uses
    /// it to show an empty result otherwise.
    NothingFound,
    /// Reading sessions failed before the tool could start.
    SessionFailed { problem: SessionProblem },
    /// `detail` contains the tool or system explanation if available.
    Failed {
        reason: FailureReason,
        detail: String,
    },
}

impl RunState {
    /// Both session read failures and tool failures allow a retry.
    pub(crate) fn failed(&self) -> bool {
        matches!(self, Self::Failed { .. } | Self::SessionFailed { .. })
    }

    /// A review succeeds if it finishes, regardless of how many suggestions it produces.
    pub(crate) fn succeeded(&self) -> bool {
        matches!(self, Self::NothingFound)
    }
}

/// A session included in a review or cited as evidence.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ReviewedSession {
    /// The ID used to open the session from the session list. The session may be gone if the tool
    /// has cleaned up old sessions.
    pub id: String,
    pub title: String,
    pub project: Option<ReviewProject>,
}

/// A single suggestion.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Suggestion {
    pub id: String,
    pub tool: ToolId,
    pub setup: String,
    pub title: String,
    pub cause: Cause,
    /// Verified facts.
    pub why: String,
    /// What the review couldn't verify.
    pub unverified: Option<String>,
    /// The recommended scope for the change.
    pub recommended: Reach,
    /// The scope the user selected. Defaults to the recommended scope.
    pub reach: Reach,
    /// The scope on the card when the user rejected the suggestion, so that Results shows the same
    /// files. `reach` stays as it was because it decides which projects can use the draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected_reach: Option<Reach>,
    /// The current draft's project. Initially, the project with the most quotes wins. Ties go to
    /// the earliest quote, then the lowest session ID and turn number.
    pub project: Option<ReviewProject>,
    /// The files to change for this project. If the list is empty, the user can't select the
    /// project.
    pub project_files: Vec<PlannedFile>,
    /// The files to change globally. If the list is empty, the user can't select "All projects".
    pub global_files: Vec<PlannedFile>,
    /// One or more quotes from the user, newest first.
    pub quotes: Vec<Quote>,
    /// The time of a previous change for the same issue, in Unix milliseconds.
    pub changed_before: Option<i64>,
    pub status: SuggestionStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<DialogueTurn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drafts: Vec<SuggestionDraft>,
    /// Increments when a new draft is saved or a backup record changes. Updating only the backup
    /// leaves the suggestion's update time unchanged.
    #[serde(default)]
    pub revision: u32,
    /// The time of the most recent status change in Unix milliseconds.
    pub updated: i64,
}

/// The kind of issue the suggestion addresses.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// No rule covers the issue.
    NoRule,
    /// The rule exists but the tool didn't load it.
    NotLoaded,
    /// The rules contradict each other.
    Conflict,
    /// The tool loaded the rule but didn't follow it.
    NotFollowed,
    /// The same steps keep recurring.
    Repeated,
}

/// Where the suggestion applies.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Project,
    /// All projects that use this tool.
    Global,
}

/// A file the suggestion explicitly lists for editing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PlannedFile {
    /// Project paths are relative to the project directory. Global paths are absolute or start with
    /// `~/`.
    pub path: String,
    /// The proposed change.
    pub change: String,
}

/// A quote from the user that serves as evidence.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Quote {
    pub session: ReviewedSession,
    /// The group number on the timeline.
    pub turn: u32,
    /// The timestamp in Unix milliseconds.
    pub time: Option<i64>,
    pub text: String,
}

/// The current status of a suggestion.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SuggestionStatus {
    /// The suggestion awaits the user's decision.
    Open,
    /// The change is underway or waiting for the previous change to finish.
    Changing {
        #[serde(skip)]
        step: Option<RunStep>,
    },
    /// The suggestion has been applied. The tool's explanation is in `note`.
    Changed {
        note: String,
        /// Display paths of files verified to have outstanding changes from this run.
        #[serde(default)]
        files: Vec<String>,
        /// Older records lack a file list. Its absence doesn't mean the run made no changes.
        #[serde(default)]
        files_known: bool,
    },
    /// The change failed. The list of changes shows any edits made before the tool stopped.
    Failed {
        reason: FailureReason,
        detail: String,
        /// Display paths of files verified to have outstanding changes from this run.
        #[serde(default)]
        files: Vec<String>,
        /// Older records lack a file list. Its absence doesn't mean the run made no changes.
        #[serde(default)]
        files_known: bool,
    },
    Rejected,
}

/// Whether the file existed before the change. Without a backup, there's no way to tell.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FileBefore {
    Existing,
    Missing,
    #[default]
    Unknown,
}

/// A file changed after the user accepted a suggestion.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ChangedFile {
    pub path: String,
    /// A unified diff with secrets masked.
    pub diff: String,
    pub added: u32,
    pub removed: u32,
    pub undo: UndoState,
    #[serde(default)]
    pub before: FileBefore,
    /// Whether the current diff matches the changes verified during this run.
    #[serde(default)]
    pub ours: bool,
}

/// Whether changes to a file can be undone now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum UndoState {
    /// Undo can restore the original file or revert just the edits from that change.
    Ready,
    /// Undo needs confirmation for overlapping edits, unverified changes, or unreadable files.
    /// `diff` compares the current file with the original or explains why the file couldn't be
    /// read.
    Conflict { diff: String },
    /// The path can't be opened safely. The interface shows the system's reason separately.
    Unavailable { detail: String },
    /// Undo is unavailable because there's no backup.
    NoBackup,
    /// Undo would leave the current file unchanged.
    AlreadyBack,
}

/// Returns the final suggestion ID when undo succeeds. If the user needs to decide, no file in the
/// set has been written yet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum UndoResult {
    Reopened { suggestion: String },
    Conflicts { conflicts: UndoConflicts },
}

/// Files that need a decision during undo. Confirmation must include the token issued when these
/// conflicts were shown.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct UndoConflicts {
    pub files: Vec<ChangedFile>,
    pub seen: String,
    /// The number of files without conflicts that can be safely restored and still need to be
    /// written.
    pub safe: u32,
}

/// How to handle files that can't be restored automatically.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Conflicts {
    /// Shows the user the diffs before writing any files.
    Ask,
    /// Restores the original contents and discards later edits.
    Restore { seen: String },
    /// Keeps the current contents and restores only the other files.
    Keep { seen: String },
}

/// When automatic reviews run, in this computer's local time.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Schedule {
    /// The hour from 0 to 23.
    pub hour: u32,
    /// The day for weekly reviews, from 1 for Monday to 7 for Sunday. Daily reviews use `None`.
    pub weekday: Option<u32>,
}

/// A scope with automatic review enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct PlannedReview {
    pub place: ReviewPlace,
    pub schedule: Schedule,
    /// The time of the last run or when automatic review was first enabled, in Unix milliseconds.
    pub last: i64,
    /// The client ID selected in the window that enabled or adjusted the schedule.
    pub client: Option<String>,
}
