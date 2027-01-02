//! Queries run records and suggestions in the window's scope. Compares files on disk only when the
//! user views changes.

use std::collections::HashSet;

use super::{ReviewError, Reviews};
use crate::change;
use crate::coverage;
use crate::follow_up;
use crate::model::{
    ChangedFile, LatestReview, PendingCount, ReviewPlace, ReviewState, RunState, Suggestion,
    SuggestionStatus,
};

impl crate::store::Book {
    /// All successful reviews are recorded as `NothingFound`. Reviews with suggestions hide only
    /// the notice. Older records lack a completion order, so the latest is determined by start time
    /// and ID.
    pub(super) fn latest_review(&self, place: &ReviewPlace) -> Option<&crate::store::History> {
        self.runs
            .values()
            .map(AsRef::as_ref)
            .filter(|row| &row.run.place == place && row.run.state.succeeded())
            .max_by_key(|row| (row.completion, row.run.started, &row.run.id))
    }

    /// Returns the IDs of visible suggestions. A new automatic suggestion needs at least two quotes
    /// to appear.
    pub(super) fn listed(&self) -> HashSet<String> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.visible)
            .map(|(id, _)| id.clone())
            .collect()
    }
}

impl Reviews {
    /// Counts queued and running tasks as well as canceled tasks still cleaning up.
    pub fn busy(&self) -> bool {
        self.work.busy(None)
    }

    /// Queries memory only. A project page lists both suggestions with evidence from that project
    /// and suggestions intended for that project.
    pub fn state(&self, place: &ReviewPlace) -> ReviewState {
        let progress = self.work.steps().clone();
        let book = self.work.store.read();
        let mut state = ReviewState {
            reviewing: self.work.busy(Some(place.tool)),
            schedule: book.schedules.get(place).map(|t| t.schedule),
            covered: book.covered(place),
            reviewed: coverage::reviewed(&book, place),
            latest: book.latest_review(place).map(|row| LatestReview {
                id: row.run.id.clone(),
                added: row.added.clone(),
                updated: row.updated.clone(),
            }),
            ..ReviewState::default()
        };
        for row in book
            .runs
            .values()
            .filter(|row| row.visible && &row.run.place == place)
        {
            let mut run = row.run.clone();
            if let RunState::Running { step } = &mut run.state {
                *step = progress.get(&run.id).cloned();
            }
            state.runs.push(run);
        }
        state.runs.sort_by_key(|r| std::cmp::Reverse(r.started));
        for entry in book.entries.values().filter(|e| e.visible) {
            let s = &entry.suggestion;
            let matches = |p: &crate::model::ReviewProject| Some(&p.id) == place.project.as_ref();
            if s.tool == place.tool
                && s.setup == place.setup
                && (place.project.is_none()
                    || s.project.as_ref().is_some_and(matches)
                    || s.quotes
                        .iter()
                        .any(|q| q.session.project.as_ref().is_some_and(matches)))
            {
                let mut s = s.clone();
                if let SuggestionStatus::Changing { step } = &mut s.status {
                    *step = progress.get(&s.id).cloned();
                }
                if let Some(turn) = s.turns.last_mut()
                    && let crate::model::TurnStatus::Running { step } = &mut turn.status
                {
                    *step = progress.get(&format!("dialogue-{}", s.id)).cloned();
                }
                state.suggestions.push(s);
            } else if matches!(s.status, SuggestionStatus::Open) {
                count(&mut state.elsewhere, s);
            }
        }
        let listed = state.suggestions.iter().map(|s| s.id.as_str());
        state.follow_ups = follow_up::all(&book, place, listed);
        state.suggestions.sort_by_key(|s| {
            let (group, count) = match s.status {
                SuggestionStatus::Open => (0, s.quotes.len()),
                _ => (1, 0),
            };
            (
                group,
                std::cmp::Reverse(count),
                std::cmp::Reverse(s.updated),
            )
        });
        state
    }

    /// Pending suggestions across all tools and projects, with one count per setup for each tool.
    pub fn pending(&self) -> Vec<PendingCount> {
        let mut counts = Vec::new();
        for entry in self.work.store.read().entries.values() {
            if entry.visible && matches!(entry.suggestion.status, SuggestionStatus::Open) {
                count(&mut counts, &entry.suggestion);
            }
        }
        counts
    }

    /// Fetches the verified suggestion again by ID. Paths or projects returned by the interface
    /// can't change the target on acceptance.
    pub fn suggestion(&self, id: &str) -> Option<Suggestion> {
        self.work
            .store
            .read()
            .entries
            .get(id)
            .filter(|e| e.visible)
            .map(|e| e.suggestion.clone())
    }

    /// Returns the last change and any current conflicts.
    pub fn changes(&self, id: &str) -> Result<Vec<ChangedFile>, ReviewError> {
        let _scope = (self.work.reading.scope)();
        let _live = self.work.changes(id)?;
        self.work
            .store
            .with_connection(|db| change::inspect(db, id))
    }
}

/// Counts a suggestion toward the total for its tool and setup.
fn count(counts: &mut Vec<PendingCount>, suggestion: &Suggestion) {
    let mut known = counts.iter_mut();
    match known.find(|row| row.tool == suggestion.tool && row.setup == suggestion.setup) {
        Some(row) => row.count += 1,
        None => counts.push(PendingCount {
            tool: suggestion.tool,
            setup: suggestion.setup.clone(),
            count: 1,
        }),
    }
}
