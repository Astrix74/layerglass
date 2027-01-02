#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use serde_json::json;

fn pair() -> Result<Answer, RunFailure> {
    let mut response = answer();
    let mut second = response["suggestions"][0].clone();
    second["title"] = json!("second rule");
    second["project_files"][0]["path"] = json!("second");
    response["suggestions"].as_array_mut().unwrap().push(second);
    Ok(Answer {
        text: response.to_string(),
    })
}

fn submit(home: &Path, reviews: &Arc<Reviews>) -> [String; 2] {
    let req = request(home, "project", &["pnpm"]);
    let place = req.place.clone();
    reviews.review(req).unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    let state = reviews.state(&place);
    assert_eq!(state.suggestions.len(), 2);
    std::array::from_fn(|i| state.suggestions[i].id.clone())
}

fn settled(reviews: &Reviews, id: &str) -> bool {
    !matches!(
        reviews.suggestion(id).unwrap().status,
        SuggestionStatus::Changing { .. }
    )
}

#[test]
fn same_folder_runs_changes_in_order_and_no_change_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let gate = Arc::new(AtomicBool::default());
    let release = gate.clone();
    let calls = Arc::new(AtomicUsize::default());
    let count = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.task.kind == TaskKind::Review {
                return pair();
            }
            let n = count.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                wait(|| release.load(Ordering::SeqCst) || cancel.is_cancelled());
                fs::write(job.task.folder.join("AGENTS.md"), "first").unwrap();
            } else {
                assert!(job.task.folder.join("AGENTS.md").exists());
                if n == 1 {
                    return Ok(Answer {
                        text: "NOT CHANGED: already correct".into(),
                    });
                }
                fs::write(job.task.folder.join("second"), "second").unwrap();
            }
            Ok(Answer::default())
        }),
    );
    let [a, b] = submit(home, &reviews);
    reviews.accept_current(choice(home, &a)).unwrap();
    wait(|| calls.load(Ordering::SeqCst) == 1);
    reviews.accept_current(choice(home, &b)).unwrap();
    assert!(reviews.work.active().waiting(&b));
    gate.store(true, Ordering::SeqCst);
    wait(|| settled(&reviews, &b));
    assert!(matches!(
        reviews.suggestion(&a).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    assert!(
        matches!(reviews.suggestion(&b).unwrap().status,SuggestionStatus::Failed{reason:FailureReason::NothingToChange,detail,files,files_known:true} if detail=="already correct" && files.is_empty())
    );
    reviews.accept_current(choice(home, &b)).unwrap();
    wait(|| settled(&reviews, &b));
    assert!(matches!(
        reviews.suggestion(&b).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[test]
fn cancelling_a_queued_retry_never_absorbs_later_edits() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let count = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.task.kind == TaskKind::Review {
                return pair();
            }
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                fs::write(job.task.folder.join("second"), "partial").unwrap();
            } else {
                wait(|| cancel.is_cancelled());
            }
            Err(RunFailure {
                reason: FailureReason::TimedOut,
                detail: String::new(),
            })
        }),
    );
    let [a, b] = submit(home, &reviews);
    reviews.accept_current(choice(home, &b)).unwrap();
    wait(|| settled(&reviews, &b));
    reviews.accept_current(choice(home, &a)).unwrap();
    reviews.accept_current(choice(home, &b)).unwrap();
    assert!(reviews.work.active().waiting(&b));
    let path = home.join("project/second");
    fs::write(&path, "later").unwrap();
    reviews.stop_change(&b);
    wait(|| settled(&reviews, &b));
    assert!(
        matches!(reviews.accept_current(choice(home,&b)),Err(ReviewError::FileChanged{path}) if path=="second")
    );
    assert_eq!(
        reviews
            .undo(&b, Conflicts::Ask)
            .unwrap()
            .conflicts()
            .files
            .len(),
        1
    );
    assert_eq!(fs::read(&path).unwrap(), b"later");
    reviews.stop_change(&a);
}

#[test]
fn windows_can_read_state_while_a_change_holds_the_queue_and_database() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (place, _) = ready(home, &reviews);
    let live = reviews.work.active();

    let (send, receive) = std::sync::mpsc::channel();
    let worker = reviews.clone();
    let query = thread::spawn(move || send.send(worker.state(&place)).unwrap());
    let result = reviews
        .work
        .store
        .with_connection(|_| Ok(receive.recv_timeout(Duration::from_secs(1))))
        .unwrap();
    drop(live);
    query.join().unwrap();
    assert_eq!(result.unwrap().suggestions.len(), 1);
}

#[test]
fn stop_cancels_running_and_queued_work_and_releases_the_lock_with_live_handles() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let started = Arc::new(AtomicUsize::default());
    let finished = Arc::new(AtomicUsize::default());
    let (calls, exits) = (started.clone(), finished.clone());
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.task.kind == TaskKind::Review && !job.task.folder.ends_with("another") {
                return pair();
            }
            if job.task.kind == TaskKind::Change {
                fs::write(job.task.folder.join("AGENTS.md"), "in progress").unwrap();
            }
            calls.fetch_add(1, Ordering::SeqCst);
            wait(|| cancel.is_cancelled());
            exits.fetch_add(1, Ordering::SeqCst);
            Err(RunFailure {
                reason: FailureReason::Cancelled,
                detail: String::new(),
            })
        }),
    );
    let [a, b] = submit(home, &reviews);
    let req = request(home, "another", &["new input"]);
    let place = req.place.clone();
    reviews.review(req).unwrap();
    reviews.accept_current(choice(home, &a)).unwrap();
    reviews.accept_current(choice(home, &b)).unwrap();
    wait(|| started.load(Ordering::SeqCst) == 2);
    let held = reviews.clone();
    thread::scope(|s| {
        s.spawn(|| reviews.stop());
        held.stop();
        assert_eq!(finished.load(Ordering::SeqCst), 2);
    });
    reviews.stop();
    assert_eq!(started.load(Ordering::SeqCst), 2);
    assert!(matches!(
        held.accept_current(choice(home, &a)),
        Err(ReviewError::Unknown)
    ));
    assert!(matches!(
        held.review(request(home, "another", &["try again"])),
        Err(ReviewError::Unknown)
    ));
    assert!(held.reopen(&b).is_err());
    assert!(held.undo(&a, Conflicts::Ask).is_err());
    assert!(held.set_schedule(&place, None, None).is_err());
    let lock = fs::File::open(home.join("app/improve.lock")).unwrap();
    lock.try_lock().unwrap();
    drop(lock);
    let next = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(matches!(
        next.state(&place).runs[0].state,
        RunState::Failed {
            reason: FailureReason::Interrupted,
            ..
        }
    ));
    for id in [&a, &b] {
        assert!(matches!(
            next.suggestion(id).unwrap().status,
            SuggestionStatus::Failed {
                reason: FailureReason::Interrupted,
                ..
            }
        ));
    }
    assert_eq!(next.changes(&a).unwrap().len(), 1);
    assert!(next.changes(&b).unwrap().is_empty());
    next.undo(&a, Conflicts::Ask).unwrap();
    assert!(!home.join("project/AGENTS.md").exists());
}

struct Listener(Mutex<Vec<Instant>>);

impl ReviewListener for Listener {
    fn changed(&self) {
        self.0.lock().unwrap().push(Instant::now());
    }
}

#[test]
fn local_review_includes_each_project_and_throttles_progress_without_losing_final_state() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let mut first = request(home, "first", &["a"]);
    let second = request(home, "second", &["b"]);
    first.place.project = None;
    first.folders.extend(second.folders);
    first.sessions.extend(second.sessions);
    let place = first.place.clone();
    let folders = [home.join("first"), home.join("second")];
    let delivered = Arc::new(Listener(Mutex::default()));
    let events = delivered.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, progress| {
            assert_eq!(job.task.folder, job.agent.home);
            assert_eq!(job.task.also, folders);
            for _ in 0..100 {
                progress(Progress {
                    kind: StepKind::Command,
                    title: "API_KEY=synthetic_progress".into(),
                    edited: vec![],
                });
            }
            wait(|| cancel.is_cancelled() || !events.0.lock().unwrap().is_empty());
            Ok(Answer {
                text: json!({"suggestions":[]}).to_string(),
            })
        }),
    );
    reviews.listen(delivered.clone());
    reviews.review(first).unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    wait(|| delivered.0.lock().unwrap().len() >= 2);
    let times = delivered.0.lock().unwrap();
    assert!(
        times
            .windows(2)
            .all(|p| p[1].duration_since(p[0]) >= Duration::from_millis(99))
    );
    assert!(matches!(
        reviews.state(&place).runs[0].state,
        RunState::NothingFound
    ));
}

#[test]
fn dismissed_reviews_stay_busy_and_notify_windows_after_cleanup() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let started = Arc::new(AtomicBool::default());
    let release = Arc::new(AtomicBool::default());
    let signal = started.clone();
    let done = release.clone();
    let reviews = open(
        home,
        Arc::new(move |_, cancel, _| {
            signal.store(true, Ordering::SeqCst);
            wait(|| cancel.is_cancelled());
            wait(|| done.load(Ordering::SeqCst));
            ok()
        }),
    );
    let req = request(home, "project", &["test"]);
    let place = req.place.clone();
    let id = reviews.review(req).unwrap();
    wait(|| started.load(Ordering::SeqCst));
    assert!(reviews.dismiss(&id) && !reviews.dismiss(&id));
    let state = reviews.state(&place);
    let other = ReviewPlace {
        tool: layerglass_core::model::ToolId::ClaudeCode,
        ..place.clone()
    };
    assert!(reviews.busy() && state.reviewing && state.runs.is_empty());
    assert!(!reviews.state(&other).reviewing);
    assert!(matches!(
        reviews.review(request(home, "other", &["new"])),
        Err(ReviewError::Busy)
    ));
    let listener = Arc::new(Listener(Mutex::default()));
    reviews.listen(listener.clone());
    let before = Instant::now();
    release.store(true, Ordering::SeqCst);
    wait(|| {
        !reviews.busy()
            && listener
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|time| *time >= before)
    });
    assert!(!reviews.state(&place).reviewing);
}

#[test]
fn dismissing_a_review_that_is_being_saved_either_keeps_its_result_or_counts_as_stopped() {
    for early in [0, 100] {
        let temp = tempfile::tempdir().unwrap();
        let answered = Arc::new(AtomicBool::default());
        let signal = answered.clone();
        let reviews = open(
            temp.path(),
            Arc::new(move |_, _, _| {
                signal.store(true, Ordering::SeqCst);
                ok()
            }),
        );
        let mut dismissing = None;
        let req = request(temp.path(), "project", &["test"]);
        let place = req.place.clone();
        let id = reviews.review(req).unwrap();
        // While the database is busy, the review result queues first, followed by cancellation.
        reviews
            .work
            .store
            .with_connection(|_| {
                if early > 0 {
                    wait(|| answered.load(Ordering::SeqCst));
                    thread::sleep(Duration::from_millis(early));
                }
                let (reviews, id) = (reviews.clone(), id.clone());
                dismissing = Some(thread::spawn(move || reviews.dismiss(&id)));
                thread::sleep(Duration::from_millis(100));
                Ok(())
            })
            .unwrap();
        let stopped = dismissing.unwrap().join().unwrap();
        wait(|| !reviews.busy());
        let state = reviews.state(&place);
        assert!(state.runs.is_empty());
        assert_eq!(state.latest.is_none(), stopped);
    }
}

#[test]
fn a_dismissal_that_cannot_be_saved_still_stops_the_tool_and_keeps_the_reason() {
    let temp = tempfile::tempdir().unwrap();
    let reviews = open(
        temp.path(),
        Arc::new(|_, cancel, _| {
            wait(|| cancel.is_cancelled());
            ok()
        }),
    );
    let req = request(temp.path(), "project", &["test"]);
    let place = req.place.clone();
    let id = reviews.review(req).unwrap();
    reviews.work.store.with_connection(|db| {
        db.execute_batch("CREATE TEMP TRIGGER fail_dismiss BEFORE DELETE ON reviews BEGIN SELECT RAISE(ABORT, 'cannot delete'); END;")?;
        Ok(())
    }).unwrap();
    assert!(reviews.dismiss(&id));
    wait(|| !reviews.busy());
    let state = &reviews.state(&place).runs[0].state;
    assert!(
        matches!(state, RunState::Failed { reason: FailureReason::Other, detail } if detail.contains("constraint")),
        "{state:?}"
    );
}

#[test]
fn retrying_after_manual_restore_publishes_changing_and_busy_together() {
    for _ in 0..3 {
        assert!(
            !saw_changing_while_idle(),
            "Changing while reviewing was false"
        );
    }
}

fn saw_changing_while_idle() -> bool {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (place, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let mut input = choice(home, &id);
    input.own_files = (0..256)
        .map(|i| input.folder.join(format!("rule-{i}.md")))
        .collect();
    reviews
        .work
        .store
        .write(|book, tx| {
            let s = &mut book.entry(&id)?.suggestion;
            s.status = SuggestionStatus::Failed {
                reason: FailureReason::Interrupted,
                detail: String::new(),
                files: vec![],
                files_known: true,
            };
            change::backup(tx, &reading(home).roots, &input, &s.project_files)?;
            for path in &input.own_files {
                fs::write(path, "edited").unwrap();
                change::edited(tx, &reading(home).roots, &input, path)?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(
        reviews
            .undo(&id, Conflicts::Ask)
            .unwrap()
            .conflicts()
            .files
            .len(),
        input.own_files.len()
    );
    for path in &input.own_files {
        fs::remove_file(path).unwrap();
    }
    let published = AtomicBool::default();
    let gate = Barrier::new(2);
    let observed = thread::scope(|scope| {
        let reader = scope.spawn(|| {
            gate.wait();
            let limit = Instant::now() + Duration::from_secs(2);
            while !published.load(Ordering::Acquire) && Instant::now() < limit {
                let state = reviews.state(&place);
                if !state.reviewing
                    && state
                        .suggestions
                        .iter()
                        .any(|s| matches!(s.status, SuggestionStatus::Changing { .. }))
                {
                    return true;
                }
            }
            false
        });
        gate.wait();
        let result = reviews.accept_current(input);
        published.store(true, Ordering::Release);
        result.unwrap();
        reader.join().unwrap()
    });
    wait(|| !reviews.busy());
    observed
}

#[test]
fn a_failed_accept_transaction_releases_the_new_job_and_queue_position() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (place, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    reviews.work.store.with_connection(|db|{
        db.execute_batch("CREATE TEMP TRIGGER fail_accept BEFORE INSERT ON suggestions BEGIN SELECT RAISE(ABORT, 'failed accept'); END;")?;
        Ok(())
    }).unwrap();
    assert!(matches!(
        reviews.accept_current(choice(home, &id)),
        Err(ReviewError::Store(_))
    ));
    assert!(!reviews.busy());
    assert!(!reviews.state(&place).reviewing);
    assert_eq!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Open
    );
    reviews
        .work
        .store
        .with_connection(|db| {
            db.execute_batch("DROP TRIGGER fail_accept")?;
            Ok(())
        })
        .unwrap();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::NothingToChange,
            ..
        }
    ));
}

#[test]
fn a_failed_dismissal_preserves_a_completed_review_and_its_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let reviews = open(
        temp.path(),
        Arc::new(|_, _, _| {
            Ok(Answer {
                text: json!({"suggestions":[]}).to_string(),
            })
        }),
    );
    let req = request(temp.path(), "project", &["test"]);
    let place = req.place.clone();
    let id = reviews.review(req).unwrap();
    wait(|| !reviews.busy());
    let before = reviews.state(&place);
    assert_eq!(before.latest.as_ref().unwrap().id, id);
    assert!(!before.reviewed.is_empty());
    assert_eq!(before.runs[0].state, RunState::NothingFound);
    reviews.work.store.with_connection(|db| {
        db.execute_batch("CREATE TEMP TRIGGER fail_hide BEFORE UPDATE ON reviews BEGIN SELECT RAISE(ABORT, 'cannot hide'); END;")?;
        Ok(())
    }).unwrap();
    assert!(!reviews.dismiss(&id));
    assert_eq!(reviews.state(&place), before);
    reviews.stop();
    let fresh = open(temp.path(), Arc::new(|_, _, _| unreachable!()));
    assert_eq!(fresh.state(&place), before);
}

#[test]
fn a_late_dismissal_error_cannot_replace_a_just_committed_review() {
    finish_before_dismissal_fallback(false);
}

#[test]
fn a_late_dismissal_error_cannot_replace_a_completed_review_in_memory() {
    finish_before_dismissal_fallback(true);
}

fn finish_before_dismissal_fallback(memory_only: bool) {
    let dir = tempfile::tempdir().unwrap();
    let released = Arc::new(AtomicBool::default());
    let gate = released.clone();
    let reviews = open(
        dir.path(),
        Arc::new(move |_, _, _| {
            wait(|| gate.load(Ordering::SeqCst));
            ok()
        }),
    );
    let req = request(dir.path(), "project", &["example"]);
    let place = req.place.clone();
    let id = reviews.review(req).unwrap();
    recovery::sql(
        &reviews,
        "CREATE TEMP TRIGGER fail_delete BEFORE DELETE ON reviews BEGIN SELECT RAISE(ABORT, 'cannot delete'); END;",
    );
    let error = reviews
        .work
        .store
        .write(|book, _| {
            book.runs.remove(&id);
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(
        reviews.work.store.read().runs[&id].run.state,
        RunState::Running { .. }
    ));

    // After the deletion rolls back, the review thread commits a successful result before the stop
    // request begins handling the earlier save error.
    released.store(true, Ordering::SeqCst);
    wait(|| !reviews.busy());
    let done = reviews.state(&place);
    assert_eq!(done.suggestions.len(), 1);
    assert_eq!(done.latest.as_ref().unwrap().id, id);
    assert!(!done.reviewed.is_empty());
    if memory_only {
        reviews.work.store.close();
    }
    assert!(!reviews.work.fail_review(&id, &error));
    let book = reviews.work.store.read();
    let row = &book.runs[&id];
    assert!(row.run.state.succeeded(), "{:?}", row.run.state);
    assert_eq!(row.completion, Some(1));
    assert!(!row.visible);
    drop(book);
    if !memory_only {
        assert_eq!(reviews.state(&place), done);
    }
    reviews.stop();
    let fresh = open(dir.path(), Arc::new(|_, _, _| unreachable!()));
    assert_eq!(fresh.state(&place), done);
}
