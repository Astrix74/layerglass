#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::model::{ReviewWindow, Schedule};

const DAILY: Schedule = Schedule {
    hour: 7,
    weekday: None,
};

fn scheduled(home: &Path) -> (Request, i64) {
    let mut input = request(home, "project", &["eligible project message"]);
    input.automatic = true;
    let at = input.sessions[0].1.turns()[0].time.unwrap();
    (input, at)
}

fn set(reviews: &Reviews, place: &ReviewPlace, last: i64) {
    reviews
        .set_schedule(place, Some(DAILY), Some("client A".into()))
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
fn a_retry_transaction_failure_preserves_the_original_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (input, at) = scheduled(home);
    let place = input.place.clone();
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    set(&reviews, &place, at - 1);
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &place), |_| Err(ReviewError::NoProgram)),
        Err(ReviewError::NoProgram)
    ));
    let old = reviews.state(&place).runs[0].clone();
    let last = reviews.timing(&place).unwrap().last;
    reviews.work.store.with_connection(|db| {
        db.execute_batch("CREATE TEMP TRIGGER fail_retry BEFORE INSERT ON reviews BEGIN SELECT RAISE(ABORT,'retry failed'); END;")?;
        Ok(())
    }).unwrap();
    assert!(matches!(
        reviews.retry(&old.id, |_, _| Ok(input)),
        Err(ReviewError::Store(_))
    ));
    assert!(!reviews.busy());
    reviews.stop();
    let fresh = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(fresh.timing(&place).unwrap().last, last);
    assert_eq!(fresh.state(&place).runs, std::slice::from_ref(&old));
    assert!(matches!(
        fresh.retry(&old.id, |_, _| {
            fresh.dismiss(&old.id);
            Ok(scheduled(home).0)
        }),
        Err(ReviewError::Unknown)
    ));
    assert!(!fresh.busy());
    assert!(fresh.state(&place).runs.is_empty());
}

#[test]
fn stopping_during_selection_leaves_the_inputs_for_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (input, at) = scheduled(home);
    let place = input.place.clone();
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    set(&reviews, &place, at - 1);
    assert!(
        reviews
            .review_planned(&due(&reviews, &place), |_| {
                reviews.stop();
                Ok(input)
            })
            .is_err()
    );
    let fresh = open(home, Arc::new(|_, _, _| ok()));
    assert_eq!(fresh.timing(&place).unwrap().last, at - 1);
    assert!(
        fresh
            .review_planned(&due(&fresh, &place), |_| Ok(scheduled(home).0))
            .unwrap()
            .is_some()
    );
    wait(|| !fresh.busy());
    assert!(!fresh.state(&place).reviewing);
}

#[test]
fn stopping_between_runner_exit_and_result_commit_keeps_the_planned_run_retriable() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (input, at) = scheduled(home);
    let place = input.place.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let gate = Arc::new(Barrier::new(2));
    let done = gate.clone();
    let reviews = open(
        home,
        Arc::new(move |_, cancel, _| {
            tx.send(cancel.clone()).unwrap();
            done.wait();
            Err(RunFailure {
                reason: FailureReason::Other,
                detail: "test failure".into(),
            })
        }),
    );
    set(&reviews, &place, at - 1);
    let run = reviews
        .review_planned(&due(&reviews, &place), |_| Ok(input))
        .unwrap()
        .unwrap();
    let token = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    thread::scope(|scope| {
        reviews
            .work
            .store
            .with_connection(|_| {
                gate.wait();
                thread::sleep(Duration::from_millis(75));
                scope.spawn(|| reviews.stop());
                for _ in 0..100 {
                    if token.is_cancelled() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            })
            .unwrap();
    });
    assert!(!reviews.busy());
    let fresh = open(home, Arc::new(|_, _, _| ok()));
    let last = fresh.timing(&place).unwrap().last;
    assert!(last >= at);
    let state = fresh.state(&place);
    assert!(
        state
            .runs
            .iter()
            .any(|row| row.id == run && matches!(row.state, RunState::Failed { .. })),
        "last={last}, runs={:?}, busy={}",
        state.runs,
        state.reviewing
    );
    fresh.retry(&run, |_, _| Ok(scheduled(home).0)).unwrap();
    wait(|| !fresh.busy());
    assert_eq!(fresh.timing(&place).unwrap().last, last);
}

#[test]
fn changing_clients_during_a_read_does_not_consume_the_interval_on_the_old_client() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut input, at) = scheduled(home);
    input.agent.program = home.join("client A");
    let place = input.place.clone();
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let log = invoked.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            log.lock().unwrap().push(job.agent.program.clone());
            ok()
        }),
    );
    set(&reviews, &place, at - 1);
    let result = reviews.review_planned(&due(&reviews, &place), |_| {
        reviews
            .set_schedule(&place, Some(DAILY), Some("client B".into()))
            .unwrap();
        Ok(input)
    });
    wait(|| !reviews.busy());
    assert_eq!(reviews.planned()[0].client.as_deref(), Some("client B"));
    assert!(
        invoked.lock().unwrap().is_empty(),
        "old program ran: {result:?}, last={:?}, before={}",
        reviews.timing(&place).map(|t| t.last),
        at - 1
    );
    assert!(matches!(result, Err(ReviewError::Busy)));
    assert_eq!(reviews.timing(&place).unwrap().last, at - 1);
}

#[test]
fn closing_a_plan_while_selecting_rejects_the_outdated_request() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (input, at) = scheduled(home);
    let place = input.place.clone();
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    set(&reviews, &place, at - 1);
    let result = reviews.review_planned(&due(&reviews, &place), |_| {
        reviews.set_schedule(&place, None, None).unwrap();
        reviews
            .set_schedule(&place, Some(DAILY), Some("client B".into()))
            .unwrap();
        Ok(input)
    });
    assert!(matches!(result, Err(ReviewError::Unknown)));
    assert!(reviews.state(&place).runs.is_empty());
    assert!(!reviews.busy());
}

#[test]
fn project_input_before_machine_activation_is_still_reviewed_once() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut input, at) = scheduled(home);
    let project = input.place.clone();
    input.place.project = None;
    let machine = input.place.clone();
    let runs = Arc::new(AtomicUsize::default());
    let seen = runs.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("eligible project message") {
                seen.fetch_add(1, Ordering::SeqCst);
            }
            ok()
        }),
    );
    set(&reviews, &project, at - 1);
    let mut later = project.clone();
    later.project = Some("another".to_owned());
    set(&reviews, &later, at + 10);
    let mut other = project.clone();
    other.setup = "other".to_owned();
    set(&reviews, &other, 1);
    let opened = now();
    reviews.set_schedule(&machine, Some(DAILY), None).unwrap();
    let timing = reviews.timing(&machine).unwrap();
    assert!(timing.last >= opened);
    assert_eq!(timing.through, at - 1);
    assert_eq!(due(&reviews, &machine).last, timing.last);
    reviews
        .set_schedule(
            &machine,
            Some(Schedule {
                hour: 9,
                weekday: None,
            }),
            Some("second".into()),
        )
        .unwrap();
    let revised = reviews.timing(&machine).unwrap();
    assert_eq!(
        (revised.last, revised.through),
        (timing.last, timing.through)
    );
    let all = reviews
        .review_planned(&due(&reviews, &machine), |_| Ok(input))
        .unwrap();
    wait(|| !reviews.busy());
    reviews.set_schedule(&machine, None, None).unwrap();
    let resumed = reviews.timing(&project).unwrap().last;
    let single = reviews
        .review_planned(&due(&reviews, &project), |_| Ok(scheduled(home).0))
        .unwrap();
    wait(|| !reviews.busy());
    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "turn={at}, project resumed={resumed}, machine={all:?}, project={single:?}"
    );
}

fn append(home: &Path, request: &mut Request, at: i64, text: &str) {
    use std::io::Write;
    let stamp: String = rusqlite::Connection::open_in_memory()
        .unwrap()
        .query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ',?1/1000.0,'unixepoch')",
            [at],
            |r| r.get(0),
        )
        .unwrap();
    let row = serde_json::json!({"timestamp":stamp,"type":"event_msg","payload":{
        "type":"item_completed","turn_id":"second","item":{"type":"UserMessage","id":"later",
        "content":[{"type":"text","text":text}]}}});
    let path = home.join(".codex/sessions/2026/12/01/rollout-project.jsonl");
    writeln!(
        fs::OpenOptions::new().append(true).open(path).unwrap(),
        "{row}"
    )
    .unwrap();
    request.sessions[0].1.read(&|| false).unwrap();
    assert_eq!(request.sessions[0].1.turns().last().unwrap().time, Some(at));
}

#[test]
fn late_input_stamped_at_the_last_read_boundary_is_not_lost() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut next, at) = scheduled(home);
    let place = next.place.clone();
    let seen = Arc::new(AtomicUsize::default());
    let runs = seen.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("arrived after the list was read") {
                runs.fetch_add(1, Ordering::SeqCst);
            }
            ok()
        }),
    );
    set(&reviews, &place, at);
    let before = now();
    assert!(
        reviews
            .review_planned(&due(&reviews, &place), |_| Err(
                ReviewError::NothingToReview
            ))
            .unwrap()
            .is_none()
    );
    let timing = reviews.timing(&place).unwrap();
    append(
        home,
        &mut next,
        timing.last,
        "arrived after the list was read",
    );
    let time = next.sessions[0].1.turns().last().unwrap().time.unwrap();
    assert!(timing.last >= before);
    assert_eq!(timing.through, timing.last - 5_000);
    assert!(time > timing.through);
    drop(reviews);
    let runs = seen.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            assert!(job.prompt.contains("arrived after the list was read"));
            runs.fetch_add(1, Ordering::SeqCst);
            ok()
        }),
    );
    assert_eq!(reviews.planned()[0].last, timing.last);
    assert_eq!(reviews.timing(&place).unwrap().through, timing.through);
    thread::sleep(Duration::from_millis(5_010));
    reviews
        .review_planned(&due(&reviews, &place), |_| Ok(next))
        .unwrap();
    wait(|| !reviews.busy());
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[test]
fn disabling_a_machine_plan_before_launch_must_not_consume_its_projects_backlog() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (mut all, at) = scheduled(home);
    let project = all.place.clone();
    all.place.project = None;
    let machine = all.place.clone();
    let hold = Arc::new(AtomicBool::default());
    let held = hold.clone();
    let mut reading = reading(home);
    reading.scope = Arc::new(move || {
        wait(|| !held.load(Ordering::SeqCst));
        scope()
    });
    let runs = Arc::new(AtomicUsize::default());
    let count = runs.clone();
    let reviews = Reviews::with_runner(
        &home.join("app"),
        reading,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("eligible project message") {
                count.fetch_add(1, Ordering::SeqCst);
            }
            ok()
        }),
    )
    .unwrap();
    set(&reviews, &project, at - 1);
    let mut later = project.clone();
    later.project = Some("another".into());
    set(&reviews, &later, at + 10);
    reviews.set_schedule(&machine, Some(DAILY), None).unwrap();
    assert_eq!(reviews.timing(&machine).unwrap().through, at - 1);
    hold.store(true, Ordering::SeqCst);
    let id = reviews
        .review_planned(&due(&reviews, &machine), |_| Ok(all))
        .unwrap()
        .unwrap();
    let started = reviews.work.store.read().schedules[&machine].last;
    reviews.set_schedule(&machine, None, None).unwrap();
    hold.store(false, Ordering::SeqCst);
    wait(|| !reviews.busy());
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    let resumed = reviews.timing(&project).unwrap();
    let run = reviews
        .review_planned(&due(&reviews, &project), |_| Ok(scheduled(home).0))
        .unwrap();
    wait(|| !reviews.busy());
    assert!(!reviews.work.store.read().runs.contains_key(&id));
    assert_eq!(resumed.through, at - 1);
    assert_eq!(resumed.last, started);
    assert_eq!(reviews.timing(&later).unwrap().through, at + 10);
    assert!(run.is_some());
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn clock_correction_across_a_due_hour_does_not_run_the_same_occurrence_twice() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let count = Arc::new(AtomicUsize::default());
    let received = count.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("one scheduled message") {
                received.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Answer {
                text: r#"{"suggestions":[]}"#.into(),
            })
        }),
    );
    let mut first = scheduled(home).0;
    let mut second = scheduled(home).0;
    let place = first.place.clone();
    let hour_ms = 3_600_000;
    let due = (now() / hour_ms + 2) * hour_ms;
    let schedule = Schedule {
        hour: ((due / hour_ms) % 24) as u32,
        weekday: None,
    };
    reviews.set_schedule(&place, Some(schedule), None).unwrap();
    append(home, &mut first, due - 60_000, "one scheduled message");
    second.sessions[0].1.read(&|| false).unwrap();
    assert_eq!(first.sessions[0].0.id, second.sessions[0].0.id);
    assert_eq!(
        second.sessions[0].1.turns().last().unwrap().time,
        Some(due - 60_000)
    );
    let arrive = |start: i64, req: Request| {
        let last = reviews.planned().remove(0).last;
        if last >= due {
            return;
        }
        let prior = reviews.timing(&place).unwrap();
        let window = ReviewWindow {
            after: prior.through,
            through: start - 5000,
        };
        reviews
            .begin(&place, Some(window), None, Some((&prior, start)), Ok(req))
            .unwrap();
        wait(|| !reviews.busy());
    };
    arrive(due, first);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let before = reviews.timing(&place).unwrap();
    assert_eq!(before.last, due);
    let corrected = reviews.planned()[0].last;
    assert!(reviews.timing(&place).unwrap().through <= now());
    arrive(due + 1000, second);
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "same UTC occurrence={due}, corrected last={corrected}, previous through={}",
        before.through
    );
    assert_eq!(corrected, due);
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    let plan = reopened.timing(&place).unwrap();
    assert_eq!(plan.last, due);
    assert!(plan.through <= now());
}

#[test]
fn the_automatic_delay_cannot_undo_a_manual_review() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let (mut automatic, first) = scheduled(home);
    let place = automatic.place.clone();
    let mut manual = request(home, "project", &["eligible project message"]);
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    set(&reviews, &place, first - 1);
    let latest = now();
    append(home, &mut manual, latest, "Just added this message");
    automatic.sessions[0].1.read(&|| false).unwrap();
    assert_eq!(automatic.sessions[0].1.summary().last_active, Some(latest));
    reviews.review(manual).unwrap();
    wait(|| !reviews.busy());
    let complete = || {
        reviews
            .state(&place)
            .reviewed
            .into_iter()
            .any(|span| span.through == Some(latest))
    };
    assert!(complete());
    reviews
        .review_planned(&due(&reviews, &place), |window| {
            assert!(window.contains(Some(first)) && !window.contains(Some(latest)));
            Ok(automatic)
        })
        .unwrap()
        .unwrap();
    wait(|| !reviews.busy());
    assert!(
        complete(),
        "the automatic review lost progress after the manual review covered the latest message"
    );
}

#[test]
fn changing_the_hour_during_selection_keeps_the_whole_interval_for_the_new_plan() {
    let dir = tempfile::tempdir().unwrap();
    let (input, at) = scheduled(dir.path());
    let place = input.place.clone();
    let calls = Arc::new(AtomicUsize::default());
    let count = calls.clone();
    let reviews = open(
        dir.path(),
        Arc::new(move |_, _, _| {
            count.fetch_add(1, Ordering::SeqCst);
            ok()
        }),
    );
    set(&reviews, &place, at - 1);
    let result = reviews.review_planned(&due(&reviews, &place), |_| {
        reviews
            .set_schedule(
                &place,
                Some(Schedule { hour: 8, ..DAILY }),
                Some("client A".into()),
            )
            .unwrap();
        Ok(input)
    });
    wait(|| !reviews.busy());
    let time = reviews.timing(&place).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!((time.last, time.through), (at - 1, at - 1));
    assert!(reviews.state(&place).runs.is_empty());
    assert!(result.is_err());
}

#[test]
fn changing_clients_before_reading_only_starts_the_new_client_once() {
    let dir = tempfile::tempdir().unwrap();
    let (mut input, at) = scheduled(dir.path());
    let place = input.place.clone();
    let invoked = Arc::new(Mutex::new(Vec::new()));
    let log = invoked.clone();
    let reviews = open(
        dir.path(),
        Arc::new(move |job, _, _| {
            log.lock().unwrap().push(job.agent.program.clone());
            ok()
        }),
    );
    set(&reviews, &place, at - 1);
    let old = due(&reviews, &place);
    reviews
        .set_schedule(&place, Some(DAILY), Some("client B".into()))
        .unwrap();
    assert!(reviews.review_planned(&old, |_| unreachable!()).is_err());
    let unchanged = reviews.timing(&place).unwrap();
    assert_eq!((unchanged.last, unchanged.through), (at - 1, at - 1));
    let current = due(&reviews, &place);
    let expected = dir.path().join("client B");
    input.agent.program = expected.clone();
    reviews
        .review_planned(&current, |_| Ok(input))
        .unwrap()
        .unwrap();
    wait(|| !reviews.busy());
    assert!(
        reviews
            .review_planned(&current, |_| unreachable!())
            .is_err()
    );
    assert_eq!(*invoked.lock().unwrap(), [expected]);
}
