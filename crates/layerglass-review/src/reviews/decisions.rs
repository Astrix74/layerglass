//! Handles accepting, rejecting, reopening, and undoing suggestions. Checks the suggestion and
//! files before committing.

use super::{Acceptance, ReviewError, Reviews, now};
use crate::change;
use crate::model::{Conflicts, Reach, Suggestion, SuggestionStatus, UndoResult};
use layerglass_core::local_path;
use std::sync::Arc;

impl Reviews {
    /// Verifies the target of the accepted suggestion and queues the change before announcing it as
    /// underway. If the commit fails, removes only this registration.
    pub fn accept(
        self: &Arc<Self>,
        acceptance: Acceptance,
        shown: &Suggestion,
    ) -> Result<(), ReviewError> {
        let _scope = (self.work.reading.scope)();
        let folder = local_path(&acceptance.folder)?;
        let home = local_path(&acceptance.agent.home)?;
        let id = acceptance.suggestion.clone();
        let mut live = self.work.changes(&id)?;

        let mut queued = false;
        let (suggestion, cancel) = self
            .work
            .store
            .write(|book, tx| {
                let entry = book.entry(&id)?;
                let s = &mut entry.suggestion;
                // Check the draft number and selected plan. Backup recovery can change the record
                // revision independently. Always take the directory and list of files to write from
                // the verified record.
                if shown.id != s.id
                    || shown.drafts.last() != s.drafts.last()
                    || shown.tool != s.tool
                    || shown.setup != s.setup
                    || match acceptance.reach {
                        Reach::Project => {
                            shown.project != s.project || shown.project_files != s.project_files
                        }
                        Reach::Global => shown.global_files != s.global_files,
                    }
                {
                    return Err(ReviewError::SuggestionChanged);
                }
                if s.talking() {
                    return Err(ReviewError::Busy);
                }
                if !matches!(
                    s.status,
                    SuggestionStatus::Open | SuggestionStatus::Failed { .. }
                ) || s.tool != acceptance.agent.tool
                    || home != entry.home
                    || match acceptance.reach {
                        Reach::Project => {
                            s.project_files.is_empty() || entry.project.as_ref() != Some(&folder)
                        }
                        Reach::Global => s.global_files.is_empty() || folder != home,
                    }
                {
                    return Err(ReviewError::Unknown);
                }
                if matches!(s.status, SuggestionStatus::Failed { .. }) {
                    change::retry(tx, &id)?;
                }
                s.status = SuggestionStatus::Changing { step: None };
                s.reach = acceptance.reach;
                s.updated = now();
                let cancel = live.queue(&id, s.tool, folder);
                queued = true;
                Ok((s.clone(), cancel))
            })
            .inspect_err(|_| {
                if queued {
                    live.remove(&id);
                }
            })?;
        let start = self.start(move |work| work.modify(acceptance, suggestion, cancel));
        if let Err(error) = start {
            live.remove(&id);
            self.work.fail_change(&id, &error);
        }
        self.work.notify();
        Ok(())
    }

    /// Stops both queued changes and changes already underway.
    pub fn stop_change(&self, suggestion: &str) {
        self.work.active().stop(suggestion);
        self.work.wake.notify_all();
    }

    /// Rejects a pending suggestion and remembers the scope on the card. If two windows act at once,
    /// only the first decision takes effect.
    pub fn reject(&self, id: &str, revision: u32, reach: Reach) -> Result<(), ReviewError> {
        let _live = self.work.accepting()?;
        self.work.store.write(|book, _| {
            let entry = book.entry(id)?;
            entry.editable(revision)?;
            let s = &mut entry.suggestion;
            let files = match reach {
                Reach::Project => &s.project_files,
                Reach::Global => &s.global_files,
            };
            if files.is_empty() {
                return Err(ReviewError::Unknown);
            }
            s.status = SuggestionStatus::Rejected;
            s.rejected_reach = Some(reach);
            s.updated = now();
            Ok(())
        })?;
        self.work.notify();
        Ok(())
    }

    /// Rechecks that every file has been restored before returning the suggestion to the list.
    /// Commits deletion of the original backups and the status change together.
    pub fn reopen(&self, id: &str) -> Result<String, ReviewError> {
        let _scope = (self.work.reading.scope)();
        let _live = self.work.changes(id)?;
        let reopened = self.work.store.write_changes(id, |book, tx| {
            let s = &mut book.entry(id)?.suggestion;
            if !matches!(
                s.status,
                SuggestionStatus::Failed { .. } | SuggestionStatus::Rejected
            ) {
                return Err(ReviewError::Unknown);
            }
            if change::release_originals(tx, id)?.is_some() {
                return Err(ReviewError::Unknown);
            }
            book.reopen(id, now())
        })?;
        self.work.notify();
        Ok(reopened)
    }

    /// Checks all conflicts first. Returns the suggestion to the pending list once all files are
    /// handled. If undo fails partway through, keeps only the remaining backups.
    pub fn undo(&self, id: &str, conflicts: Conflicts) -> Result<UndoResult, ReviewError> {
        let _scope = (self.work.reading.scope)();
        let _live = self.work.changes(id)?;
        let plan = self.work.store.write_changes(id, |book, tx| {
            let entry = book
                .entries
                .get(id)
                .filter(|e| e.visible)
                .ok_or(ReviewError::Unknown)?;
            if !matches!(
                entry.suggestion.status,
                SuggestionStatus::Changed { .. } | SuggestionStatus::Failed { .. }
            ) {
                return Err(ReviewError::Unknown);
            }
            change::prepare_undo(tx, id, conflicts, &self.conflict_seed)
        })?;
        let restore = match plan {
            change::Undo::Ask(conflicts) => return Ok(UndoResult::Conflicts { conflicts }),
            change::Undo::Ready(restore) => restore,
        };
        let result = self.work.store.write_changes(id, |book, tx| {
            match restore.apply(tx, id) {
                Ok(()) => {
                    let suggestion = book.reopen(id, now())?;
                    Ok(Ok(UndoResult::Reopened { suggestion }))
                }
                // If a file write fails, still commit the completed work. If the database fails,
                // roll back to the state where the entire set is unverified.
                Err(error @ ReviewError::CannotUndo { .. }) => Ok(Err(error)),
                Err(error) => Err(error),
            }
        });
        self.work.notify();
        result?
    }
}
