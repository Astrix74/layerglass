//! Masks and saves the user's message before queuing the task. The backend requests read-only
//! access and saves the reply together with any new draft.

mod target;
use std::sync::PoisonError;
pub use target::{DialogueRequest, DialogueTarget};

use layerglass_core::agents::{RunFailure, Task, TaskKind};
use layerglass_core::{mask, model::FailureReason};

use super::{ReviewError, Reviews, background::Background, now, tasks::REVIEW_LIMIT};
use crate::model::{DialogueTurn, DraftAuthor, Reach, TurnStatus};
use crate::run::{Cancel, Job};
use crate::{material, verdict};

const MESSAGE_LIMIT: usize = 4000;

impl Reviews {
    /// Returns the saved turn number immediately. A listener shared by all windows reports
    /// subsequent progress.
    pub fn send_message(&self, mut request: DialogueRequest) -> Result<u32, ReviewError> {
        let _scope = (self.work.reading.scope)();
        let mut live = self.work.accepting()?;
        let id = request.shown.id.clone();
        let number = self.work.store.write(|book, _| {
            let entry = book.entry(&id)?;
            entry.editable(request.shown.revision)?;
            request.check(entry)?;
            let s = &mut entry.suggestion;
            if request.shown.quotes != s.quotes {
                return Err(ReviewError::SuggestionChanged);
            }
            let files = match request.source {
                Reach::Global => &s.global_files,
                Reach::Project => &s.project_files,
            };
            if files.is_empty() || request.message.chars().count() > MESSAGE_LIMIT {
                return Err(ReviewError::Unknown);
            }
            if request.message.trim().is_empty()
                && request
                    .scope
                    .as_ref()
                    .is_none_or(|scope| s.drafts.iter().any(|draft| draft.has(scope)))
            {
                return Err(ReviewError::NothingToReview);
            }
            request.shown = s.clone();
            request.message = mask(request.message.trim());
            let number = s.turns.last().map_or(1, |turn| turn.number + 1);
            s.turns.push(DialogueTurn {
                number,
                message: request.message.clone(),
                scope: request.scope.clone(),
                sent: now(),
                status: TurnStatus::Queued,
            });
            s.trim_history();
            Ok(number)
        })?;
        let key = format!("dialogue-{id}");
        let cancel = live.queue(&key, request.agent.tool, request.folder.clone());
        if let Err(error) = self.start(move |work| work.dialogue(request, cancel)) {
            live.remove(&key);
            self.work.dialogue_failure(&id, error);
        }
        self.work.notify();
        Ok(number)
    }

    /// Checks the queued or running turn number so a stale window can't stop the next turn by
    /// mistake.
    pub fn cancel_message(&self, id: &str, number: u32) -> bool {
        let mut live = self.work.active();
        let current = self.work.store.read().entries.get(id).is_some_and(|e| {
            let s = &e.suggestion;
            s.talking() && s.turns.last().is_some_and(|t| t.number == number)
        });
        if current {
            live.stop(&format!("dialogue-{id}"));
            self.work.wake.notify_all();
        }
        current
    }
}

impl Background {
    /// Finalization and cancellation share the queue lock. If cancellation comes first, the reply
    /// is discarded. If the commit comes first, cancellation has no effect.
    fn dialogue(&self, mut request: DialogueRequest, cancel: Cancel) {
        let key = format!("dialogue-{}", request.shown.id);
        let result = self.answer(&mut request, &key, &cancel);
        let id = &request.shown.id;
        let _scope = (self.reading.scope)();
        let mut live = self.active();
        let saved = self.store.write(|book, _| {
            let entry = book.entry(id)?;
            let status = if live.closing || cancel.is_cancelled() {
                TurnStatus::Failed {
                    reason: if live.closing {
                        FailureReason::Interrupted
                    } else {
                        FailureReason::Cancelled
                    },
                    detail: String::new(),
                }
            } else {
                request.check(entry)?;
                match result? {
                    Err(failure) => TurnStatus::Failed {
                        reason: failure.reason,
                        detail: mask(&failure.detail),
                    },
                    Ok(verdict::DialogueAnswer::Reply(reply, proposal)) => {
                        let draft = if let Some(mut updated) = proposal {
                            entry.evidence_roots = entry.evidence_folders();
                            entry.project = if let Some(project) = request.target() {
                                let folder = entry.check_project(&project.id, &request.folder)?;
                                entry
                                    .evidence_roots
                                    .insert(project.id.clone(), folder.clone());
                                Some(folder)
                            } else {
                                None
                            };
                            updated.quotes = entry.suggestion.quotes.clone();
                            updated.turns = std::mem::take(&mut entry.suggestion.turns);
                            updated.updated = now();
                            let number = updated.record_draft(DraftAuthor::Tool);
                            entry.suggestion = *updated;
                            entry.revised = true;
                            Some(number)
                        } else {
                            None
                        };
                        TurnStatus::Answered { reply, draft }
                    }
                    Ok(verdict::DialogueAnswer::Switch(_)) => return Err(ReviewError::Unknown),
                }
            };
            entry
                .suggestion
                .turns
                .last_mut()
                .ok_or(ReviewError::Unknown)?
                .status = status;
            Ok(())
        });
        if let Err(error) = saved {
            self.dialogue_failure(id, error);
        }
        self.steps().remove(&key);
        live.remove(&key);
        drop(live);
        self.wake.notify_all();
        self.notify();
    }

    /// Only the first reply can request a scope change. The second run reuses the original message
    /// and cancellation token. The first reply stays out of the discussion.
    fn answer(
        &self,
        request: &mut DialogueRequest,
        key: &str,
        cancel: &Cancel,
    ) -> Result<Result<verdict::DialogueAnswer, RunFailure>, ReviewError> {
        let first = self.run_turn(request, key, cancel)?;
        let Ok(verdict::DialogueAnswer::Switch(scope)) = first else {
            return Ok(first);
        };
        if cancel.is_cancelled() {
            return Err(ReviewError::Unknown);
        }
        {
            let _scope = (self.reading.scope)();
            let entry = self
                .store
                .read()
                .entries
                .get(&request.shown.id)
                .cloned()
                .ok_or(ReviewError::Unknown)?;
            request.redirect(&entry, scope)?;
            self.store.write(|book, _| {
                let entry = book.entry(&request.shown.id)?;
                request.check(entry)?;
                let turn = entry
                    .suggestion
                    .turns
                    .last_mut()
                    .ok_or(ReviewError::Unknown)?;
                turn.scope = request.scope.clone();
                turn.status = TurnStatus::Queued;
                Ok(())
            })?;
        }
        self.active().redirect(key, request.folder.clone());
        self.wake.notify_all();
        self.steps().remove(key);
        self.notify();
        self.run_turn(request, key, cancel)
    }

    /// Waits for the tool and directory, then rechecks permissions and marks the turn as running. A
    /// second run uses the scope saved when the turn was queued again.
    fn run_turn(
        &self,
        request: &mut DialogueRequest,
        key: &str,
        cancel: &Cancel,
    ) -> Result<Result<verdict::DialogueAnswer, RunFailure>, ReviewError> {
        {
            let mut live = self.active();
            while live.waiting_for_turn(key, request.agent.tool) && !cancel.is_cancelled() {
                live = self.wake.wait(live).unwrap_or_else(PoisonError::into_inner);
            }
            if cancel.is_cancelled() {
                return Err(ReviewError::Unknown);
            }
            live.begin(key);
        }
        {
            let _scope = (self.reading.scope)();
            self.store.write(|book, _| {
                let entry = book.entry(&request.shown.id)?;
                request.check(entry)?;
                if request.scope.is_none() {
                    request
                        .projects
                        .retain(|id, path| entry.check_project(id, path).is_ok());
                }
                let turn = entry
                    .suggestion
                    .turns
                    .last_mut()
                    .ok_or(ReviewError::Unknown)?;
                turn.status = TurnStatus::Running { step: None };
                Ok(())
            })?;
        }
        self.notify();
        let Some(schema) = material::dialogue_schema(request.scope.is_some()) else {
            return Ok(Err(RunFailure {
                reason: FailureReason::Other,
                detail: "Invalid built-in dialogue schema".into(),
            }));
        };
        let (prompt, evidence) = material::dialogue(request, schema)?;
        let job = Job {
            agent: &request.agent,
            task: Task {
                kind: TaskKind::Review,
                folder: &request.folder,
                also: &[],
            },
            prompt: &prompt,
            schema: Some(schema),
            limit: REVIEW_LIMIT,
        };
        if cancel.is_cancelled() {
            return Err(ReviewError::Unknown);
        }
        Ok(
            (self.run)(&job, cancel, &mut |step| self.progress(key, &step)).and_then(|answer| {
                let _scope = (self.reading.scope)();
                verdict::dialogue(request, &self.reading.roots, &answer.text, evidence)
            }),
        )
    }

    /// Ends the turn even if saving fails. The draft remains usable. If the database is temporarily
    /// unwritable, updates memory first.
    fn dialogue_failure(&self, id: &str, error: ReviewError) {
        self.store.show_failure(|book| {
            if let Ok(entry) = book.entry(id)
                && let Some(turn) = entry.suggestion.turns.last_mut()
            {
                turn.status = TurnStatus::Failed {
                    reason: FailureReason::Other,
                    detail: error.detail(),
                };
            }
        });
    }
}
