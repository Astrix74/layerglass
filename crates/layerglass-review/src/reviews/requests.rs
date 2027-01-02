//! Registers a review of the selected sessions. Retries preserve the original scope, time interval,
//! and display criteria.

use std::sync::Arc;

use super::{Request, ReviewError, Reviews, now};
use crate::model::{ReviewPlace, ReviewRun, ReviewWindow, RunState};
use crate::store::{Book, History, Timing};
use layerglass_core::{mask, model::FailureReason};

impl Request {
    /// Uses the same test to select projects and list sessions actually reviewed in this run.
    /// Another reply from the tool doesn't count as new input.
    pub fn has_input(session: &layerglass_core::Session, window: Option<ReviewWindow>) -> bool {
        session
            .review_inputs()
            .any(|(_, time, _)| window.is_none_or(|interval| interval.contains(time)))
    }
}

impl Reviews {
    /// Cancels and dismisses a review. Returns whether it stopped an unfinished review. For
    /// completed reviews, only the entry on the page disappears.
    pub fn dismiss(&self, run: &str) -> bool {
        let Ok(mut active) = self.work.accepting() else {
            return false;
        };
        let saved = self.work.store.write(|book, _| {
            let Some(item) = book.runs.get_mut(run) else {
                return Ok(false);
            };
            let running = matches!(item.run.state, RunState::Running { .. });
            if running {
                book.runs.remove(run);
            } else {
                Arc::make_mut(item).visible = false;
            }
            Ok(running)
        });
        // Stop the tool even if the transaction fails to start. Completed reviews keep their
        // original results and notices.
        let stopped = saved.unwrap_or_else(|error| {
            let stopped = self.work.fail_review(run, &error);
            if !stopped {
                eprintln!(
                    "Layerglass: could not hide a finished review: {}",
                    error.detail()
                );
            }
            stopped
        });
        if stopped {
            active.stop(run);
        }
        self.work.notify();
        stopped
    }

    /// Checks that the tool is idle before reading sessions and again just before registration.
    pub fn ensure_idle(&self, place: &ReviewPlace) -> Result<(), ReviewError> {
        if self.work.accepting()?.busy(place.tool) {
            Err(ReviewError::Busy)
        } else {
            Ok(())
        }
    }

    /// Returns the ID immediately for a manual review. Automatic reviews also check the latest
    /// schedule.
    pub fn review(self: &Arc<Self>, request: Request) -> Result<String, ReviewError> {
        let place = request.place.clone();
        self.begin(&place, None, None, None, Ok(request))?
            .ok_or(ReviewError::NothingToReview)
    }

    /// Rereads the sessions from the failed review. Preserves the original interval and automatic
    /// review display criteria without changing the scheduled run time.
    pub fn retry(
        self: &Arc<Self>,
        id: &str,
        read: impl FnOnce(&ReviewRun, Option<ReviewWindow>) -> Result<Request, ReviewError>,
    ) -> Result<String, ReviewError> {
        let original = self
            .work
            .store
            .read()
            .runs
            .get(id)
            .cloned()
            .filter(|row| row.visible && row.run.state.failed())
            .ok_or(ReviewError::Unknown)?;
        self.ensure_idle(&original.run.place)?;
        let request = read(&original.run, original.window)?;
        self.begin(
            &original.run.place,
            original.window,
            Some(id),
            None,
            Ok(request),
        )?
        .ok_or(ReviewError::NothingToReview)
    }

    /// Checks the scope and registers the run. A busy tool leaves the schedule unchanged. Scheduled
    /// runs record their start time here and advance the cutoff immediately only if there's nothing
    /// to review.
    pub(super) fn begin(
        self: &Arc<Self>,
        place: &ReviewPlace,
        window: Option<ReviewWindow>,
        retry: Option<&str>,
        plan: Option<(&Timing, i64)>,
        mut request: Result<Request, ReviewError>,
    ) -> Result<Option<String>, ReviewError> {
        let started = plan.map_or_else(now, |(_, start)| start);
        let mut sessions = Vec::new();
        if let Ok(input) = &mut request {
            if &input.place != place
                || input.agent.tool != place.tool
                || input.automatic != window.is_some()
            {
                return Err(ReviewError::Unknown);
            }
            input.sessions.retain_mut(|(row, session)| {
                row.title = mask(&row.title);
                if let Some(project) = &mut row.project {
                    project.name = mask(&project.name);
                }
                let eligible = Request::has_input(session, window);
                if eligible {
                    sessions.push(row.clone());
                }
                eligible
            });
        }
        let mut live = self.work.accepting()?;
        if live.busy(place.tool) || matches!(request, Err(ReviewError::Busy)) {
            return Err(ReviewError::Busy);
        }
        if (window.is_none() || retry.is_some()) && sessions.is_empty() {
            return Err(ReviewError::NothingToReview);
        }
        let id = self.work.store.write(|book, tx| {
            let empty = matches!(request, Err(ReviewError::NothingToReview))
                || (sessions.is_empty() && request.is_ok());
            if let Some(old) = retry {
                let history = book
                    .runs
                    .get(old)
                    .filter(|h| h.visible && h.run.state.failed())
                    .ok_or(ReviewError::Unknown)?;
                if !history.run.sessions.is_empty()
                    && !history
                        .run
                        .sessions
                        .iter()
                        .map(|s| &s.id)
                        .eq(sessions.iter().map(|s| &s.id))
                {
                    return Err(ReviewError::Unknown);
                }
            } else if let (Some(interval), Some((timing, _))) = (window, plan) {
                let through = if empty {
                    interval.through
                } else {
                    timing.through
                };
                book.advance(place, timing, started, through)?;
            }
            if empty {
                return Ok(None);
            }
            let id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
            let state = match &request {
                Ok(_) => RunState::Running { step: None },
                Err(ReviewError::Session(problem)) => RunState::SessionFailed {
                    problem: problem.clone(),
                },
                Err(ReviewError::NoProgram) => RunState::Failed {
                    reason: FailureReason::NotFound,
                    detail: String::new(),
                },
                Err(error) => RunState::Failed {
                    reason: FailureReason::Other,
                    detail: error.detail(),
                },
            };
            let run = ReviewRun {
                id: id.clone(),
                place: place.clone(),
                started,
                sessions,
                automatic: window.is_some(),
                window,
                state,
            };
            for old in book.runs.values_mut().filter(|old| old.visible) {
                if old.run.state.succeeded()
                    && old.run.place.tool == run.place.tool
                    && old.run.place.setup == run.place.setup
                    && contains_sessions(&run, &old.run)
                {
                    Arc::make_mut(old).visible = false;
                }
            }
            let coverage = request
                .as_ref()
                .map(|req| crate::coverage::snapshot(book, req, window))
                .unwrap_or_default();
            book.runs.insert(
                id.clone(),
                Arc::new(History {
                    run,
                    window,
                    visible: true,
                    completion: None,
                    suggestions: Vec::new(),
                    added: Vec::new(),
                    updated: Vec::new(),
                    coverage,
                    retry_of: retry.map(str::to_owned),
                }),
            );
            if request.is_err() {
                book.finish_review(&id);
            }
            Ok(Some(id))
        })?;
        match (id, request) {
            (Some(id), Ok(request)) => {
                let cancel = live.review(&id, place.tool);
                let key = id.clone();
                if let Err(error) =
                    self.start(move |work| work.review(&key, request, window, cancel))
                {
                    live.remove(&id);
                    self.work.fail_review(&id, &error);
                }
                self.work.notify();
                Ok(Some(id))
            }
            (None, _) => {
                self.work.notify();
                Ok(None)
            }
            (Some(_), Err(error)) => {
                self.work.notify();
                Err(error)
            }
        }
    }
}

/// An empty list means session IDs aren't available yet, so it can't establish whether one review
/// includes all sessions from another.
fn contains_sessions(new: &ReviewRun, old: &ReviewRun) -> bool {
    !old.sessions.is_empty()
        && old
            .sessions
            .iter()
            .all(|row| new.sessions.iter().any(|s| s.id == row.id))
}

impl Book {
    /// Replaces a failure notice only once a result is available. A failed automatic review
    /// preserves the previous progress so the next run resumes there.
    pub(crate) fn finish_review(&mut self, id: &str) {
        let Some(current) = self.runs.get(id).cloned() else {
            return;
        };
        let run = &current.run;
        let success = run.state.succeeded();
        if success
            && let Some(window) = current.window
            && let Some(timing) = self.schedules.get_mut(&run.place)
            && timing.through == window.after
        {
            timing.through = window.through;
        }
        let totals = success.then(|| crate::coverage::totals(self, &run.place));
        let previous_auto = (run.automatic && current.retry_of.is_none())
            .then(|| {
                self.runs
                    .values()
                    .filter(|old| {
                        old.visible
                            && old.run.id != id
                            && old.run.place == run.place
                            && old.run.automatic
                            && old.run.state.failed()
                    })
                    .max_by_key(|old| old.run.started)
                    .map(|old| old.run.id.as_str())
            })
            .flatten();
        let mut replaced = Vec::new();
        for (key, old) in &self.runs {
            if key == id
                || !old.visible
                || !old.run.state.failed()
                || old.run.place.tool != run.place.tool
                || old.run.place.setup != run.place.setup
            {
                continue;
            }
            let retry = current.retry_of.as_ref() == Some(key);
            let scheduled = previous_auto == Some(key.as_str());
            let remove = if old.run.sessions.is_empty() {
                retry || scheduled
            } else if let Some(all) = &totals {
                old.run.sessions.iter().all(|row| {
                    let Some(wanted) = old.coverage.get(&row.id) else {
                        return retry;
                    };
                    all.get(row.id.as_str()).is_some_and(|(latest, sent)| {
                        latest.generation == wanted.generation
                            && !wanted.requested.is_empty()
                            && sent.covers(&wanted.requested)
                    })
                })
            } else {
                scheduled
                    || (run.place == old.run.place
                        && current.window == old.window
                        && run.sessions.len() == old.run.sessions.len()
                        && contains_sessions(run, &old.run))
            };
            if remove {
                replaced.push(key.clone());
            }
        }
        for key in replaced {
            // Keep the latest read's evidence that messages changed so earlier reviews can't count
            // toward coverage again.
            if let Some(old) = self.runs.get_mut(&key) {
                Arc::make_mut(old).visible = false;
            }
        }
    }
}
