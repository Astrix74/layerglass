//! Runs changes in the same directory one at a time, saves the originals, and verifies which files
//! the tool actually changed.

use super::{Acceptance, ReviewError, background::Background, now, tasks::stopped};
use crate::model::{PlannedFile, Reach, Suggestion, SuggestionStatus};
use crate::{
    change, material,
    run::{Cancel, Job},
};
use layerglass_core::agents::{Answer, RunFailure, Task, TaskKind};
use layerglass_core::{mask, model::FailureReason};
use std::sync::PoisonError;
use std::time::Duration;

const CHANGE_LIMIT: Duration = Duration::from_secs(15 * 60);

impl Background {
    /// Runs only the first task in the queue for each directory. Canceling a queued task leaves
    /// project files unread and creates no backups.
    pub fn modify(&self, acceptance: Acceptance, suggestion: Suggestion, cancel: Cancel) {
        let id = &suggestion.id;
        let mut active = self.active();
        while active.waiting(id) && !cancel.is_cancelled() {
            active = self
                .wake
                .wait(active)
                .unwrap_or_else(PoisonError::into_inner);
        }
        active.begin(id);
        drop(active);
        let files = match acceptance.reach {
            Reach::Global => &suggestion.global_files,
            Reach::Project => &suggestion.project_files,
        };
        let mut attempt = if cancel.is_cancelled() {
            Ok(None)
        } else {
            let _scope = (self.reading.scope)();
            self.store
                .write_changes(id, |book, tx| {
                    // For revised drafts, recheck resolved paths because a link may have changed
                    // targets while the task was queued.
                    let entry = book.entries.get(id).ok_or(ReviewError::Unknown)?;
                    if entry.revised
                        && (entry.home != layerglass_core::local_path(&acceptance.agent.home)?
                            || (acceptance.reach == Reach::Project
                                && entry.project.as_ref()
                                    != Some(&layerglass_core::local_path(&acceptance.folder)?))
                            || !change::within_selection(
                                &self.reading.roots,
                                &acceptance.agent,
                                acceptance.reach,
                                &acceptance.folder,
                                files,
                            ))
                    {
                        return Err(ReviewError::SuggestionChanged);
                    }
                    change::backup(tx, &self.reading.roots, &acceptance, files)
                })
                .map(Some)
        };
        self.notify();
        let result = match &mut attempt {
            Ok(Some(attempt)) if !cancel.is_cancelled() => {
                self.change_result(&acceptance, &suggestion, files, attempt, &cancel)
            }
            Ok(_) => Err(stopped()),
            Err(error) => Err(RunFailure {
                reason: FailureReason::Other,
                detail: error.detail(),
            }),
        };
        let mut live = self.active();
        let closing = live.closing;
        let interrupted = closing
            || cancel.is_cancelled()
            || result.as_ref().is_err_and(|error| {
                matches!(
                    error.reason,
                    FailureReason::Cancelled | FailureReason::Interrupted | FailureReason::TimedOut
                )
            });
        let saved = self.store.write_changes(id, |book, tx| {
            let item = &mut book.entry(id)?.suggestion;
            let completion = if let Ok(Some(attempt)) = attempt {
                let _scope = (self.reading.scope)();
                if attempt.reported.is_empty()
                    && result
                        .as_ref()
                        .is_ok_and(|answer| answer.text.trim_start().starts_with("NOT CHANGED:"))
                {
                    if interrupted {
                        change::recover(tx, id)?;
                    } else {
                        change::declined(tx, id)?;
                    }
                    change::Completion::default()
                } else {
                    attempt.reconcile(tx, &self.reading.roots, &acceptance)?;
                    change::finish(tx, id, &attempt, interrupted)?
                }
            } else {
                change::Completion::default()
            };
            item.status = match result {
                _ if closing => SuggestionStatus::Failed {
                    files: completion.files,
                    files_known: true,
                    reason: FailureReason::Interrupted,
                    detail: String::new(),
                },
                Ok(_) if cancel.is_cancelled() => SuggestionStatus::Failed {
                    files: completion.files,
                    files_known: true,
                    reason: FailureReason::Cancelled,
                    detail: String::new(),
                },
                Err(error) => SuggestionStatus::Failed {
                    files: completion.files,
                    files_known: true,
                    reason: error.reason,
                    detail: mask(&error.detail),
                },
                Ok(_) if completion.unverified.is_some() => SuggestionStatus::Failed {
                    files: completion.files,
                    files_known: true,
                    reason: FailureReason::Other,
                    detail: completion.unverified.unwrap_or_default(),
                },
                Ok(answer) if completion.count == 0 => SuggestionStatus::Failed {
                    files: completion.files,
                    files_known: true,
                    reason: FailureReason::NothingToChange,
                    detail: mask(answer.text.trim().trim_start_matches("NOT CHANGED:").trim()),
                },
                Ok(answer) => SuggestionStatus::Changed {
                    files: completion.files,
                    files_known: true,
                    note: mask(&answer.text),
                },
            };
            item.updated = now();
            Ok(())
        });
        if let Err(error) = saved {
            live.unfinished.insert(id.clone());
            self.fail_change(id, &error);
        }
        self.steps().remove(id);
        live.remove(id);
        drop(live);
        self.wake.notify_all();
        self.notify();
    }

    /// Starts the tool only after the backup transaction commits. Registers each edit as soon as
    /// it's reported so the edit remains visible even after cancellation.
    fn change_result(
        &self,
        acceptance: &Acceptance,
        suggestion: &Suggestion,
        files: &[PlannedFile],
        attempt: &mut change::Attempt,
        cancel: &Cancel,
    ) -> Result<Answer, RunFailure> {
        let prompt = material::change(suggestion, acceptance.reach, files);
        let job = Job {
            agent: &acceptance.agent,
            task: Task {
                kind: TaskKind::Change,
                folder: &acceptance.folder,
                also: &attempt.also,
            },
            prompt: &prompt,
            schema: None,
            limit: CHANGE_LIMIT,
        };
        let mut failure = None;
        let result = (self.run)(&job, cancel, &mut |p| {
            self.progress(&suggestion.id, &p);
            for path in p.edited {
                let _scope = (self.reading.scope)();
                let saved = self.store.write_changes(&suggestion.id, |_, db| {
                    change::edited(db, &self.reading.roots, acceptance, &path)
                });
                self.notify();
                attempt.reported.insert(path, saved.is_ok());
                if let Err(error) = saved {
                    failure = Some(RunFailure {
                        reason: FailureReason::Other,
                        detail: error.detail(),
                    });
                    cancel.cancel();
                }
            }
        });
        failure.map_or(result, Err)
    }
}
