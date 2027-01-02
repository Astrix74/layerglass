#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::model::Schedule;

#[test]
fn busy_dismiss_schedule_and_missing_program_preserve_the_right_time() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let runs = Arc::new(AtomicUsize::default());
    let count = runs.clone();
    let reviews = open(
        home,
        Arc::new(move |_, cancel, _| {
            count.fetch_add(1, Ordering::SeqCst);
            wait(|| cancel.is_cancelled());
            ok()
        }),
    );
    let req = request(home, "project", &["old"]);
    let p = req.place.clone();
    let all = ReviewPlace {
        project: None,
        ..p.clone()
    };
    let mut schedule = Schedule {
        hour: 12,
        weekday: None,
    };
    reviews.set_schedule(&p, Some(schedule), None).unwrap();
    let first = reviews.timing(&p).unwrap().last;
    schedule.hour = 18;
    reviews.set_schedule(&p, Some(schedule), None).unwrap();
    assert_eq!(reviews.timing(&p).unwrap().last, first);
    reviews.set_schedule(&all, Some(schedule), None).unwrap();
    assert_eq!(reviews.planned().len(), 1);
    assert_eq!(reviews.state(&p).covered, Some(schedule));
    let machine_last = reviews.timing(&all).unwrap().last;
    reviews.set_schedule(&all, None, None).unwrap();
    assert_eq!(reviews.timing(&p).unwrap().through, first);
    assert_eq!(reviews.timing(&p).unwrap().last, machine_last);
    let id = reviews.review(req).unwrap();
    wait(|| runs.load(Ordering::SeqCst) == 1);
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &p), |_| unreachable!()),
        Err(ReviewError::Busy)
    ));
    assert_eq!(reviews.planned()[0].last, machine_last);
    reviews.dismiss(&id);
    wait(|| reviews.timing(&p).is_ok());
    assert!(reviews.state(&p).runs.is_empty());
    let mut req = request(home, "project", &["old"]);
    req.automatic = true;
    assert_eq!(
        reviews
            .review_planned(&due(&reviews, &p), |since| {
                assert_eq!(since.after, first);
                Ok(req)
            })
            .unwrap(),
        None
    );
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    let last = reviews.timing(&p).unwrap().last;
    assert!(last > first);
    assert!(matches!(
        reviews.review_planned(&due(&reviews, &p), |since| {
            assert_eq!(since.after, first.max(last - 5_000));
            Err(ReviewError::NoProgram)
        }),
        Err(ReviewError::NoProgram)
    ));
    assert!(matches!(
        reviews.state(&p).runs[0].state,
        RunState::Failed {
            reason: FailureReason::NotFound,
            ..
        }
    ));
    reviews.set_schedule(&p, None, None).unwrap();
    assert!(reviews.planned().is_empty());
    assert!(reviews.timing(&p).is_err());
    reviews.set_schedule(&p, Some(schedule), None).unwrap();
    let mut end = None;
    reviews
        .review_planned(&due(&reviews, &p), |_| {
            thread::sleep(Duration::from_millis(5));
            end = Some(now());
            Err(ReviewError::NothingToReview)
        })
        .unwrap();
    assert!(reviews.timing(&p).unwrap().last < end.unwrap());
}

#[test]
fn auto_filters_by_time_and_switching_off_cancels_without_a_result() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let started = Arc::new(AtomicBool::default());
    let signal = started.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            assert!(!job.prompt.contains("older correction"));
            assert!(job.prompt.contains("later correction"));
            signal.store(true, Ordering::SeqCst);
            wait(|| cancel.is_cancelled());
            ok()
        }),
    );
    let mut req = request(home, "project", &["older correction", "later correction"]);
    req.automatic = true;
    let p = req.place.clone();
    let first = req.sessions[0].1.turns()[0].time.unwrap();
    reviews
        .set_schedule(
            &p,
            Some(Schedule {
                hour: 11,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    reviews
        .work
        .store
        .write(|book, _| {
            let plan = book.schedules.get_mut(&p).unwrap();
            plan.last = first;
            plan.through = first;
            Ok(())
        })
        .unwrap();
    reviews
        .review_planned(&due(&reviews, &p), |since| {
            assert_eq!(since.after, first);
            Ok(req)
        })
        .unwrap();
    wait(|| started.load(Ordering::SeqCst));
    reviews.set_schedule(&p, None, None).unwrap();
    wait(|| !reviews.work.active().busy(p.tool));
    assert!(reviews.state(&p).runs.is_empty());
    assert!(reviews.state(&p).suggestions.is_empty());
}

#[test]
fn input_appended_during_a_scheduled_read_is_sent_only_once() {
    use std::io::Write;
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let runs = Arc::new(AtomicUsize::default());
    let count = runs.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("added while reading") {
                count.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Answer {
                text: r#"{"suggestions":[]}"#.into(),
            })
        }),
    );
    let mut first = request(home, "project", &["older"]);
    let mut second = request(home, "project", &["older"]);
    first.automatic = true;
    second.automatic = true;
    let place = first.place.clone();
    reviews
        .set_schedule(
            &place,
            Some(Schedule {
                hour: 12,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    reviews
        .review_planned(&due(&reviews, &place), |_| {
            thread::sleep(Duration::from_millis(10));
            let time: String = rusqlite::Connection::open_in_memory()
                .unwrap()
                .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let row = serde_json::json!({"timestamp":time,"type":"event_msg","payload":{
                "type":"item_completed","turn_id":"next","item":{"type":"UserMessage","id":"new",
                "content":[{"type":"text","text":"added while reading"}]}
            }});
            let path = home.join(".codex/sessions/2026/12/01/rollout-project.jsonl");
            let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
            writeln!(file, "{row}").unwrap();
            first.sessions[0].1.read(&|| false).unwrap();
            Ok(first)
        })
        .unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    thread::sleep(Duration::from_millis(5_010));
    reviews
        .review_planned(&due(&reviews, &place), |_| {
            second.sessions[0].1.read(&|| false).unwrap();
            Ok(second)
        })
        .unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn a_scheduled_review_waits_while_the_same_tool_is_applying_a_change() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let changing = Arc::new(AtomicBool::default());
    let signal = changing.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.task.kind == TaskKind::Change {
                signal.store(true, Ordering::SeqCst);
                wait(|| cancel.is_cancelled());
            }
            ok()
        }),
    );
    let (place, id) = ready(home, &reviews);
    let mut req = request(home, "project", &["old", "new correction"]);
    req.automatic = true;
    let since = req.sessions[0].1.turns()[0].time.unwrap();
    reviews
        .set_schedule(
            &place,
            Some(Schedule {
                hour: 12,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    reviews
        .work
        .store
        .write(|book, _| {
            let plan = book.schedules.get_mut(&place).unwrap();
            plan.last = since;
            plan.through = since;
            Ok(())
        })
        .unwrap();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| changing.load(Ordering::SeqCst));
    assert!(reviews.busy());
    assert!(reviews.state(&place).reviewing);
    assert!(matches!(
        reviews.review(request(home, "other", &["test"])),
        Err(ReviewError::Busy)
    ));
    let result = reviews.review_planned(&due(&reviews, &place), |_| Ok(req));
    let last = reviews.planned()[0].last;
    reviews.stop();
    assert!(
        matches!(result, Err(ReviewError::Busy)) && last == since,
        "{result:?}, last={last}, since={since}"
    );
}

#[test]
fn resuming_a_project_schedule_skips_input_already_reviewed_by_the_machine_schedule() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let runs = Arc::new(AtomicUsize::default());
    let count = runs.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.prompt.contains("project correction") {
                count.fetch_add(1, Ordering::SeqCst);
            }
            Ok(Answer {
                text: r#"{"suggestions":[]}"#.into(),
            })
        }),
    );
    let mut req = request(home, "project", &["older", "project correction"]);
    req.automatic = true;
    let project = req.place.clone();
    req.place.project = None;
    let all = req.place.clone();
    let since = req.sessions[0].1.turns()[0].time.unwrap();
    for place in [&project, &all] {
        reviews
            .set_schedule(
                place,
                Some(Schedule {
                    hour: 12,
                    weekday: None,
                }),
                None,
            )
            .unwrap();
        reviews
            .work
            .store
            .write(|book, _| {
                let plan = book.schedules.get_mut(place).unwrap();
                plan.last = since;
                plan.through = since;
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(reviews.planned().len(), 1);
    reviews
        .review_planned(&due(&reviews, &all), |_| Ok(req))
        .unwrap();
    wait(|| !reviews.work.active().busy(all.tool));
    reviews.set_schedule(&all, None, None).unwrap();
    let mut req = request(home, "project", &["older", "project correction"]);
    req.automatic = true;
    reviews
        .review_planned(&due(&reviews, &project), |_| Ok(req))
        .unwrap();
    wait(|| !reviews.work.active().busy(project.tool));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn overlapping_wakeups_after_reopening_consume_missed_input_only_once() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let data = || {
        let mut req = request(home, "project", &["please use pnpm"]);
        req.automatic = true;
        req
    };
    let req = data();
    let place = req.place.clone();
    let schedule = Schedule {
        hour: 7,
        weekday: None,
    };
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    reviews.set_schedule(&place, Some(schedule), None).unwrap();
    let backdate = |reviews: &Reviews| {
        reviews
            .work
            .store
            .write(|book, _| {
                let plan = book.schedules.get_mut(&place).unwrap();
                plan.last = 1;
                plan.through = 1;
                Ok(())
            })
            .unwrap()
    };
    backdate(&reviews);
    drop(reviews);
    let runs = Arc::new(AtomicUsize::default());
    let count = runs.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            assert!(job.prompt.contains("please use pnpm"));
            count.fetch_add(1, Ordering::SeqCst);
            ok()
        }),
    );
    let result = reviews.review_planned(&due(&reviews, &place), |first| {
        assert_eq!(first.after, 1);
        let second = reviews
            .review_planned(&due(&reviews, &place), |window| {
                assert_eq!(window.after, first.after);
                Ok(data())
            })
            .unwrap();
        assert!(second.is_some());
        wait(|| !reviews.busy());
        Ok(req)
    });
    assert!(matches!(result, Err(ReviewError::Unknown)));
    assert_eq!(
        reviews
            .review_planned(&due(&reviews, &place), |_| Ok(data()))
            .unwrap(),
        None
    );
    assert_eq!(reviews.work.store.read().runs.len(), 1);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    backdate(&reviews);
    let before_close = due(&reviews, &place);
    let stale = reviews.review_planned(&before_close, |window| {
        assert_eq!(window.after, 1);
        reviews.set_schedule(&place, None, None).unwrap();
        Ok(data())
    });
    assert!(matches!(stale, Err(ReviewError::Unknown)));
    assert!(matches!(
        reviews.review_planned(&before_close, |_| unreachable!()),
        Err(ReviewError::Unknown)
    ));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}
