//! Each suggestion keeps its own discussion and draft history. Turn and draft numbers increase
//! independently within each suggestion.

use super::{Cause, FailureReason, PlannedFile, Reach, ReviewProject, RunStep, Suggestion};
use serde::{Deserialize, Serialize};

const HISTORY_LIMIT: usize = 40;

/// The target the user specifies. Defaults to the plan currently on display.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DraftScope {
    Global,
    Project { id: String },
}

/// A turn begins when the user sends a message. Times are in Unix milliseconds.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DialogueTurn {
    pub number: u32,
    pub message: String,
    pub scope: Option<DraftScope>,
    pub sent: i64,
    pub status: TurnStatus,
}

/// Saves the reply and the new draft together. Failure, interruption, and cancellation all preserve
/// the original message so the user can resend it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum TurnStatus {
    Queued,
    Running {
        #[serde(skip)]
        step: Option<RunStep>,
    },
    Answered {
        reply: String,
        draft: Option<u32>,
    },
    Failed {
        reason: FailureReason,
        detail: String,
    },
}

/// The source of a draft. Switching plans and restoring an earlier draft also count as user
/// actions.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DraftAuthor {
    Review,
    Tool,
    User,
}

/// Preserves all plans available at the time so the user can still see the files for the other
/// scope after restoring the original draft.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SuggestionDraft {
    pub number: u32,
    pub author: DraftAuthor,
    pub created: i64,
    pub title: String,
    pub cause: Cause,
    pub why: String,
    pub unverified: Option<String>,
    pub reach: Reach,
    pub project: Option<ReviewProject>,
    pub project_files: Vec<PlannedFile>,
    pub global_files: Vec<PlannedFile>,
}

impl Suggestion {
    /// Adding evidence can't enable global changes if the original draft didn't allow them.
    pub(crate) fn allows_global(&self) -> bool {
        self.drafts
            .first()
            .is_some_and(|d| !d.global_files.is_empty())
    }

    /// Only the last turn of a suggestion can be queued or running.
    pub(crate) fn talking(&self) -> bool {
        self.turns.last().is_some_and(|turn| {
            matches!(turn.status, TurnStatus::Queued | TurnStatus::Running { .. })
        })
    }

    /// Compares the draft and its revision, ignoring progress and additional evidence.
    pub(crate) fn same_draft(&self, shown: &Self) -> bool {
        self.id == shown.id
            && self.revision == shown.revision
            && self.tool == shown.tool
            && self.setup == shown.setup
            && self.project == shown.project
            && self.project_files == shown.project_files
            && self.global_files == shown.global_files
            && self.reach == shown.reach
            && self.title == shown.title
            && self.why == shown.why
            && self.cause == shown.cause
            && self.unverified == shown.unverified
    }

    /// Saves the current contents. The first draft keeps the revision already in the database. Each
    /// subsequent save increments it so stale windows can be detected even after restoring
    /// identical contents.
    pub(crate) fn record_draft(&mut self, author: DraftAuthor) -> u32 {
        let number = self.drafts.last().map_or(1, |d| d.number + 1);
        if number > 1 {
            self.revision = self.revision.saturating_add(1);
        }
        self.drafts.push(SuggestionDraft {
            number,
            author,
            created: self.updated,
            title: self.title.clone(),
            why: self.why.clone(),
            cause: self.cause,
            unverified: self.unverified.clone(),
            reach: self.reach,
            project: self.project.clone(),
            project_files: self.project_files.clone(),
            global_files: self.global_files.clone(),
        });
        self.trim_history();
        number
    }

    /// Always keeps draft 1 and reserves the remaining slots for the most recent drafts.
    pub(crate) fn trim_history(&mut self) {
        let extra = self.drafts.len().saturating_sub(HISTORY_LIMIT);
        if extra > 0 {
            self.drafts.drain(1..1 + extra);
        }
        let extra = self.turns.len().saturating_sub(HISTORY_LIMIT);
        self.turns.drain(..extra);
    }

    /// Places the restored history before the current suggestion's history and adjusts the draft
    /// numbers referenced by replies accordingly. The current plan remains the last draft.
    pub(crate) fn prepend_history(&mut self, old: &Self) {
        let draft_offset = old.drafts.last().map_or(0, |d| d.number);
        let turn_offset = old.turns.last().map_or(0, |t| t.number);
        for draft in &mut self.drafts {
            draft.number += draft_offset;
        }
        for turn in &mut self.turns {
            turn.number += turn_offset;
            if let TurnStatus::Answered {
                draft: Some(number),
                ..
            } = &mut turn.status
            {
                *number += draft_offset;
            }
        }
        self.drafts.splice(..0, old.drafts.iter().cloned());
        self.turns.splice(..0, old.turns.iter().cloned());
        self.trim_history();
        self.revision = self.revision.saturating_add(1);
    }
}
