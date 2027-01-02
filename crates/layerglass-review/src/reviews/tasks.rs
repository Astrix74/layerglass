//! Prepares material, runs tasks, and saves results in the background. Gets the current mount table
//! from the app each time it rereads user files.

use layerglass_core::agents::{RunFailure, Task, TaskKind};
use layerglass_core::{mask, model::FailureReason};
use std::sync::Arc;
use std::time::Duration;

use super::{Request, ReviewError, background::Background, now};
use crate::model::{ReviewWindow, RunState};
use crate::{
    material,
    run::{Cancel, Job},
    verdict,
};

pub(super) const REVIEW_LIMIT: Duration = Duration::from_secs(30 * 60);

impl Background {
    /// Keeps only a snapshot of the in-memory records when reading sessions to avoid holding the
    /// data lock throughout the run.
    pub fn review(&self, id: &str, request: Request, window: Option<ReviewWindow>, cancel: Cancel) {
        let outcome = self.review_result(id, &request, window, &cancel);
        if let Err(error) = outcome {
            self.fail_review(id, &error);
        }
        self.steps().remove(id);
        self.active().remove(id);
        self.wake.notify_all();
        self.notify();
    }

    /// Uses the tool selected at startup to review one or more projects. After cancellation, even a
    /// complete reply produces no suggestions.
    fn review_result(
        &self,
        id: &str,
        request: &Request,
        window: Option<ReviewWindow>,
        cancel: &Cancel,
    ) -> Result<(), ReviewError> {
        let material = {
            let _scope = (self.reading.scope)();
            let book = self.store.read().clone();
            material::prepare(request, &book, window)?
        };
        let mut also = Vec::new();
        let folder = match &request.place.project {
            Some(project) => request.folders.get(project).ok_or(ReviewError::Unknown)?,
            None => {
                also.extend(request.folders.values().cloned());
                also.sort();
                also.dedup();
                &request.agent.home
            }
        };
        let prompt = material.prompt();
        let job = Job {
            agent: &request.agent,
            task: Task {
                kind: TaskKind::Review,
                folder,
                also: &also,
            },
            prompt: &prompt,
            schema: Some(material::SCHEMA),
            limit: REVIEW_LIMIT,
        };
        let started = !cancel.is_cancelled();
        let result = if !started {
            Err(stopped())
        } else {
            (self.run)(&job, cancel, &mut |p| self.progress(id, &p))
        };
        let result = result.and_then(|answer| {
            verdict::parse(&answer.text).ok_or(RunFailure {
                reason: FailureReason::Unreadable,
                detail: String::new(),
            })
        });
        let _scope = (self.reading.scope)();
        self.store.write(|book, tx| {
            let Some(mut row) = book.runs.remove(id) else {
                return Ok(());
            };
            let history = Arc::make_mut(&mut row);
            if started {
                crate::coverage::record(&mut history.coverage, &material.quotes);
            }
            // User cancellation has already removed the record or recorded why removal failed. On
            // app exit, preserve the interval and the option to retry.
            history.run.state = if history.run.state.failed() {
                history.run.state.clone()
            } else if cancel.is_cancelled() {
                RunState::Failed {
                    reason: FailureReason::Interrupted,
                    detail: String::new(),
                }
            } else {
                match result {
                    Ok(rows) => {
                        let mut query = tx.prepare("SELECT DISTINCT suggestion FROM changes")?;
                        let pending = query
                            .query_map([], |row| row.get(0))?
                            .collect::<rusqlite::Result<_>>()?;
                        let check = verdict::Verdict {
                            pending: &pending,
                            request,
                            roots: &self.reading.roots,
                            material: &material,
                            now: now(),
                            run: id,
                        };
                        let before = book.listed();
                        history.suggestions = check.apply(book, rows);
                        let after = book.listed();
                        (history.updated, history.added) = history
                            .suggestions
                            .iter()
                            .filter(|id| after.contains(*id))
                            .cloned()
                            .partition(|id| before.contains(id));
                        // Commit results in sequence on the same write connection so queuing and
                        // system clock changes can't affect completion order.
                        let previous = book
                            .latest_review(&history.run.place)
                            .and_then(|row| row.completion);
                        history.completion = Some(previous.unwrap_or_default().saturating_add(1));
                        history.visible = history.suggestions.is_empty();
                        for evidence in history.coverage.values_mut() {
                            evidence.requested = Default::default();
                        }
                        history.run.sessions.retain(|session| {
                            material.quotes.iter().any(|q| q.session.id == session.id)
                        });
                        RunState::NothingFound
                    }
                    Err(error) => RunState::Failed {
                        reason: error.reason,
                        detail: mask(&error.detail),
                    },
                }
            };
            book.runs.insert(id.to_owned(), row);
            book.finish_review(id);
            Ok(())
        })
    }
}

/// Uses the same explanation for cancellation before tool startup as for cancellation by the
/// runner.
pub(super) fn stopped() -> RunFailure {
    RunFailure {
        reason: FailureReason::Cancelled,
        detail: String::new(),
    }
}
