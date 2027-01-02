#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::model::{ReviewWindow, Schedule};

const DAILY: Schedule = Schedule {
    hour: 7,
    weekday: None,
};

fn schedule(reviews: &Reviews, place: &ReviewPlace, last: i64) {
    reviews
        .set_schedule(place, Some(DAILY), Some("second".into()))
        .unwrap();
    reviews
        .work
        .store
        .write(|book, _| {
            let plan = book.schedules.get_mut(place).unwrap();
            plan.last = last;
            plan.through = last;
            Ok(())
        })
        .unwrap();
}

#[test]
fn retry_after_a_missing_program_uses_the_original_window_even_after_reopening() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut input = request(home, "project", &["earlier message", "eligible correction"]);
    input.automatic = true;
    let place = input.place.clone();
    let after = input.sessions[0].1.turns()[0].time.unwrap();
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    schedule(&reviews, &place, after);
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &place), |_| Err(ReviewError::NoProgram)),
        Err(ReviewError::NoProgram)
    ));
    assert_eq!(reviews.timing(&place).unwrap().through, after);
    let through = reviews.state(&place).runs[0].window.unwrap().through;
    let old = reviews.state(&place).runs[0].id.clone();
    drop(reviews);

    let prompt = Arc::new(Mutex::new(String::new()));
    let seen = prompt.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            *seen.lock().unwrap() = job.prompt.to_owned();
            ok()
        }),
    );
    assert!(matches!(
        reviews.retry(&old, |_, _| Err(ReviewError::NothingToReview)),
        Err(ReviewError::NothingToReview)
    ));
    assert_eq!(reviews.state(&place).runs[0].id, old);
    let window = Some(ReviewWindow { after, through });
    let new = reviews
        .retry(&old, |run, interval| {
            assert_eq!(interval, window);
            assert!(run.automatic && run.sessions.is_empty());
            Ok(input)
        })
        .unwrap();
    wait(|| !reviews.busy());
    let prompt = prompt.lock().unwrap();
    assert!(!prompt.contains("earlier message"));
    assert!(prompt.contains("eligible correction"));
    assert_eq!(reviews.timing(&place).unwrap().through, through);
    assert!(reviews.state(&place).suggestions.is_empty());
    let book = reviews.work.store.read();
    assert!(!book.runs[&old].visible);
    assert_eq!(book.runs[&new].window, window);
    assert!(book.runs[&new].run.automatic);
    assert_eq!(book.entries.len(), 1);
}

#[test]
fn retry_with_known_sessions_excludes_newer_turns_and_rejects_a_different_session() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut input = request(home, "project", &["before period", "within period"]);
    input.automatic = true;
    let place = input.place.clone();
    let turns = input.sessions[0].1.turns();
    let after = turns[0].time.unwrap();
    let through = turns.last().unwrap().time.unwrap();
    let reviews = open(
        home,
        Arc::new(|_, _, _| {
            Err(RunFailure {
                reason: FailureReason::Other,
                detail: String::new(),
            })
        }),
    );
    schedule(&reviews, &place, after);
    let old = reviews
        .review_planned(&due(&reviews, &place), |_| Ok(input))
        .unwrap()
        .unwrap();
    wait(|| !reviews.busy());
    reviews
        .work
        .store
        .write(|book, _| {
            Arc::make_mut(book.runs.get_mut(&old).unwrap()).window =
                Some(ReviewWindow { after, through });
            Ok(())
        })
        .unwrap();
    drop(reviews);
    let prompt = Arc::new(Mutex::new(String::new()));
    let seen = prompt.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            *seen.lock().unwrap() = job.prompt.to_owned();
            ok()
        }),
    );
    let mut wrong = request(home, "project", &["before period", "within period"]);
    wrong.automatic = true;
    wrong.sessions[0].0.id = "different".into();
    assert!(matches!(
        reviews.retry(&old, |_, _| Ok(wrong)),
        Err(ReviewError::Unknown)
    ));
    assert_eq!(reviews.state(&place).runs[0].id, old);
    let mut retry = request(
        home,
        "project",
        &["before period", "within period", "after period"],
    );
    retry.automatic = true;
    let new = reviews
        .retry(&old, |run, interval| {
            assert_eq!(run.sessions, [retry.sessions[0].0.clone()]);
            assert_eq!(interval, Some(ReviewWindow { after, through }));
            Ok(retry)
        })
        .unwrap();
    wait(|| !reviews.busy());
    let prompt = prompt.lock().unwrap();
    assert!(!prompt.contains("before period"));
    assert!(prompt.contains("within period"));
    assert!(!prompt.contains("after period"));
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let book = reviews.work.store.read();
    assert!(!book.runs[&old].visible);
    assert_eq!(
        book.runs[&new].window,
        Some(ReviewWindow { after, through })
    );
    assert!(book.runs[&new].run.automatic);
}

#[test]
fn manual_retry_keeps_single_occurrences_visible() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let failed = AtomicBool::default();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            if failed.swap(true, Ordering::SeqCst) {
                ok()
            } else {
                Ok(Answer::default())
            }
        }),
    );
    let input = request(home, "project", &["pnpm"]);
    let place = input.place.clone();
    let old = reviews.review(input).unwrap();
    wait(|| !reviews.busy());
    let new = reviews
        .retry(&old, |run, window| {
            assert!(!run.automatic);
            assert!(window.is_none());
            Ok(request(home, "project", &["pnpm"]))
        })
        .unwrap();
    wait(|| !reviews.busy());
    assert_ne!(old, new);
    assert_eq!(reviews.state(&place).suggestions.len(), 1);
    assert!(!reviews.work.store.read().runs[&old].visible);
}

#[test]
fn planned_saves_clock_corrections_and_preserves_the_selected_client() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let place = request(home, "project", &["old"]).place;
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    schedule(&reviews, &place, i64::MAX);
    let before = now();
    let plans = reviews.planned();
    assert!((before..=now()).contains(&plans[0].last));
    assert_eq!(plans[0].client.as_deref(), Some("second"));
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(reviews.timing(&place).unwrap().last, plans[0].last);
    assert_eq!(reviews.planned(), plans);
    reviews.set_schedule(&place, Some(DAILY), None).unwrap();
    assert_eq!(
        reviews.planned(),
        [crate::model::PlannedReview {
            place,
            schedule: DAILY,
            last: plans[0].last,
            client: None
        }]
    );
}

#[test]
fn failed_machine_review_shares_attempt_time_but_preserves_project_progress() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let project = request(home, "project", &["old"]).place;
    let machine = ReviewPlace {
        project: None,
        ..project.clone()
    };
    let other = ReviewPlace {
        setup: "other".into(),
        ..project.clone()
    };
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    for place in [&project, &machine, &other] {
        schedule(&reviews, place, 1);
    }
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &machine), |_| Err(ReviewError::NoProgram)),
        Err(ReviewError::NoProgram)
    ));
    let through = reviews.timing(&machine).unwrap().through;
    let last = reviews.timing(&machine).unwrap().last;
    assert_eq!(through, 1);
    assert!(last > 1);
    {
        let book = reviews.work.store.read();
        assert_eq!(book.schedules[&project].through, 1);
        assert_eq!(book.schedules[&project].last, 1);
    }
    reviews.set_schedule(&machine, None, None).unwrap();
    assert_eq!(reviews.timing(&project).unwrap().last, last);
    assert_eq!(reviews.timing(&project).unwrap().through, through);
    assert_eq!(reviews.timing(&other).unwrap().last, 1);
}

#[test]
fn planned_corrects_future_input_even_when_the_execution_time_is_valid() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let place = request(home, "project", &["old"]).place;
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let last = now() - 1;
    schedule(&reviews, &place, last);
    reviews
        .work
        .store
        .write(|book, _| {
            book.schedules.get_mut(&place).unwrap().through = i64::MAX;
            Ok(())
        })
        .unwrap();
    let before = now();
    assert_eq!(reviews.planned()[0].last, last);
    let through = reviews.timing(&place).unwrap().through;
    assert!((before..=now()).contains(&through));
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(reopened.timing(&place).unwrap().through, through);
}

#[test]
fn manual_review_of_another_project_preserves_the_failed_window() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let mut first = request(home, "first", &["Original message to review"]);
    first.automatic = true;
    let place = first.place.clone();
    schedule(&reviews, &place, 0);
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &place), |_| Err(ReviewError::NoProgram)),
        Err(ReviewError::NoProgram)
    ));
    let failed = reviews.state(&place).runs[0].id.clone();
    reviews
        .review(request(home, "second", &["Another project"]))
        .unwrap();
    wait(|| !reviews.busy());
    let retry = reviews.retry(&failed, |_, _| Ok(first));
    assert!(
        retry.is_ok(),
        "couldn't retry this review after reviewing another project: {retry:?}"
    );
}

#[test]
fn repeated_automatic_failures_keep_one_retry_and_do_not_skip_input() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let place = request(home, "project", &["Review this message"]).place;
    let calls = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            assert!(job.prompt.contains("Review this message"));
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(Answer::default())
            } else {
                ok()
            }
        }),
    );
    schedule(&reviews, &place, 1);
    for _ in 0..2 {
        assert!(matches!(
            reviews.review_planned(&due(&reviews, &place), |window| {
                assert_eq!(window.after, 1);
                Err(ReviewError::NoProgram)
            }),
            Err(ReviewError::NoProgram)
        ));
        assert_eq!(reviews.state(&place).runs.len(), 1);
        assert_eq!(reviews.timing(&place).unwrap().through, 1);
    }
    for success in [false, true] {
        reviews
            .review_planned(&due(&reviews, &place), |window| {
                assert_eq!(window.after, 1);
                let mut req = request(home, "project", &["Review this message"]);
                req.automatic = true;
                Ok(req)
            })
            .unwrap();
        wait(|| !reviews.busy());
        assert_eq!(reviews.timing(&place).unwrap().through > 1, success);
        let failures = reviews
            .state(&place)
            .runs
            .into_iter()
            .filter(|r| matches!(r.state, RunState::Failed { .. }))
            .count();
        assert_eq!(failures, usize::from(!success));
    }
}

#[test]
fn cancelling_a_retry_keeps_the_original_failure_and_does_not_count_as_reviewed() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |_, cancel, _| {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                return Ok(Answer::default());
            }
            wait(|| cancel.is_cancelled());
            ok()
        }),
    );
    let input = || request(home, "project", &["Please check this"]);
    let place = input().place;
    let first = reviews.review(input()).unwrap();
    wait(|| !reviews.busy());
    let second = reviews.retry(&first, |_, _| Ok(input())).unwrap();
    wait(|| calls.load(Ordering::SeqCst) == 2);
    assert_eq!(reviews.state(&place).runs.len(), 2);
    reviews.dismiss(&second);
    wait(|| !reviews.busy());
    let state = reviews.state(&place);
    assert_eq!(state.runs.len(), 1);
    assert_eq!(state.runs[0].id, first);
    assert!(state.reviewed.is_empty());
}

#[test]
fn a_no_op_retry_does_not_count_the_previous_partial_edit_as_a_success() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let attempts = AtomicUsize::new(0);
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                fs::write(job.task.folder.join("AGENTS.md"), "partial").unwrap();
                return Err(RunFailure {
                    reason: FailureReason::TimedOut,
                    detail: String::new(),
                });
            }
            Ok(Answer {
                text: "NOT CHANGED: issue no longer applies".into(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| {
        matches!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Failed { .. }
        )
    });
    assert_eq!(reviews.changes(&id).unwrap().len(), 1);
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| {
        !matches!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Changing { .. }
        )
    });
    let status = reviews.suggestion(&id).unwrap().status;
    assert!(
        matches!(
            status,
            SuggestionStatus::Failed {
                reason: FailureReason::NothingToChange,
                ref detail,
                ref files,
                files_known: true,
            } if detail == "issue no longer applies" && files.is_empty()
        ),
        "{status:?}"
    );
    assert_eq!(reviews.changes(&id).unwrap().len(), 1);
    assert!(reviews.changes(&id).unwrap()[0].diff.contains("+partial"));
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let conflict = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert!(conflict.files[0].diff.contains("+partial"));
    reviews
        .undo(
            &id,
            Conflicts::Restore {
                seen: conflict.seen,
            },
        )
        .unwrap();
    assert!(!home.join("project/AGENTS.md").exists());
}
