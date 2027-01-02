//! The interface uses the local calendar to decide when to start a review. The backend checks that
//! automatic review is enabled, filters sessions by the last reviewed time, and shares a lock with
//! manual reviews.

use std::sync::Arc;

use super::{Request, ReviewError, Reviews, now};
use crate::model::{PlannedReview, ReviewPlace, ReviewWindow, RunState, Schedule};
use crate::store::{Book, Timing};

/// The tool may take a few seconds to record a user message. Leaving the last five seconds for the
/// next review avoids missing messages still being written.
const WRITE_DELAY_MS: i64 = 5_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

impl Timing {
    /// Preserves the last run time when the clock moves back slightly so the same run doesn't
    /// trigger twice. The review cutoff can never exceed the current time.
    fn corrected(&self, now: i64) -> (i64, i64) {
        let last = if self.last > now.saturating_add(DAY_MS) {
            now
        } else {
            self.last
        };
        (last, self.through.min(now))
    }
}

impl Book {
    /// Advances only the schedule read for this run. Projects covered by the "This Mac" schedule
    /// inherit its progress only when that schedule is disabled.
    pub(super) fn advance(
        &mut self,
        place: &ReviewPlace,
        prior: &Timing,
        started: i64,
        through: i64,
    ) -> Result<(), ReviewError> {
        if self.covered(place).is_some() {
            return Err(ReviewError::Unknown);
        }
        let time = self
            .schedules
            .get_mut(place)
            .filter(|t| t.last == prior.last && t.through == prior.through)
            .ok_or(ReviewError::Unknown)?;
        if time != prior {
            return Err(ReviewError::Busy);
        }
        time.last = started;
        time.through = through;
        Ok(())
    }

    /// When the "This Mac" schedule is disabled, projects resume where completed reviews left off.
    /// Each project must review the interval of any run being canceled.
    fn disable(&mut self, place: &ReviewPlace) {
        let Some(plan) = self.schedules.remove(place) else {
            return;
        };
        if place.project.is_some() {
            return;
        }
        for (scope, project) in &mut self.schedules {
            if scope.tool == place.tool && scope.setup == place.setup && scope.project.is_some() {
                project.last = project.last.max(plan.last);
                project.through = project.through.max(plan.through);
            }
        }
    }

    /// When "This Mac" first takes over, starts at the earliest unfinished point among projects
    /// using the same setup.
    fn start_at(&self, place: &ReviewPlace, opened: i64) -> i64 {
        if place.project.is_some() {
            return opened;
        }
        self.schedules
            .iter()
            .filter(|(p, _)| p.tool == place.tool && p.setup == place.setup && p.project.is_some())
            .map(|(_, schedule)| schedule.through)
            .min()
            .unwrap_or(opened)
    }

    /// The "This Mac" schedule covers all projects using the same setup.
    pub(super) fn covered(&self, place: &ReviewPlace) -> Option<Schedule> {
        place.project.as_ref()?;
        self.schedules
            .get(&ReviewPlace {
                project: None,
                ..place.clone()
            })
            .map(|t| t.schedule)
    }
}

impl Reviews {
    /// Returns schedules that "This Mac" doesn't already cover. The interface uses the current time
    /// zone to decide which are due.
    pub fn planned(&self) -> Vec<PlannedReview> {
        if self.ensure_open().is_err() {
            return Vec::new();
        }
        let time = now();
        let needs_correction = self
            .work
            .store
            .read()
            .schedules
            .values()
            .any(|item| item.corrected(time) != (item.last, item.through));
        if needs_correction
            && let Err(error) = self.work.store.write(|book, _| {
                let time = now();
                for item in book.schedules.values_mut() {
                    (item.last, item.through) = item.corrected(time);
                }
                Ok(())
            })
        {
            eprintln!(
                "Layerglass: could not save corrected schedule time: {}",
                error.detail()
            );
        }
        let book = self.work.store.read();
        book.schedules
            .iter()
            .filter(|(p, _)| book.covered(p).is_none())
            .map(|(place, time)| PlannedReview {
                place: place.clone(),
                schedule: time.schedule,
                last: time.last,
                client: time.client.clone(),
            })
            .collect()
    }

    /// Checks whether the tool is idle before reading sessions to avoid unnecessary reads.
    pub(super) fn timing(&self, place: &ReviewPlace) -> Result<Timing, ReviewError> {
        self.ensure_idle(place)?;
        let book = self.work.store.read();
        book.schedules
            .get(place)
            .filter(|_| book.covered(place).is_none())
            .cloned()
            .ok_or(ReviewError::Unknown)
    }

    /// The schedule may change during either scanning or session reading. Checks the due schedule
    /// before reading sessions and verifies the full progress record again at registration.
    pub fn review_planned(
        self: &Arc<Self>,
        plan: &PlannedReview,
        read: impl FnOnce(ReviewWindow) -> Result<Request, ReviewError>,
    ) -> Result<Option<String>, ReviewError> {
        let place = &plan.place;
        let timing = self.timing(place)?;
        if timing.last != plan.last {
            return Err(ReviewError::Unknown);
        }
        if timing.schedule != plan.schedule || timing.client != plan.client {
            return Err(ReviewError::Busy);
        }
        let started = now();
        // Reading can take several seconds. Leave messages added to other sessions during that time
        // for the next review.
        let window = ReviewWindow {
            after: timing.through,
            through: started.saturating_sub(WRITE_DELAY_MS).max(timing.through),
        };
        self.begin(
            place,
            Some(window),
            None,
            Some((&timing, started)),
            read(window),
        )
    }

    /// Preserves progress when the scheduled time changes. Disabling the schedule cancels any
    /// automatic review underway in that scope.
    pub fn set_schedule(
        &self,
        place: &ReviewPlace,
        schedule: Option<Schedule>,
        client: Option<String>,
    ) -> Result<(), ReviewError> {
        if schedule
            .is_some_and(|s| s.hour >= 24 || s.weekday.is_some_and(|d| !(1..=7).contains(&d)))
        {
            return Err(ReviewError::InvalidSchedule);
        }
        let mut live = self.work.accepting()?;
        let cancelled = self.work.store.write(|book, _| {
            let mut cancelled = Vec::new();
            if let Some(schedule) = schedule {
                if let Some(plan) = book.schedules.get_mut(place) {
                    plan.schedule = schedule;
                    plan.client = client;
                } else {
                    let last = now();
                    let through = book.start_at(place, last);
                    book.schedules.insert(
                        place.clone(),
                        Timing {
                            schedule,
                            last,
                            through,
                            client,
                        },
                    );
                }
            } else {
                book.runs.retain(|id, row| {
                    let stop = row.run.automatic
                        && &row.run.place == place
                        && matches!(row.run.state, RunState::Running { .. });
                    if stop {
                        cancelled.push(id.clone());
                    }
                    !stop
                });
                book.disable(place);
            }
            Ok(cancelled)
        })?;
        for id in cancelled {
            live.stop(&id);
        }
        self.work.notify();
        Ok(())
    }
}
