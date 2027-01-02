#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;

fn confirm_from_an_older_window(restore: bool) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("project/AGENTS.md");
    let left = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Change {
                fs::write(job.task.folder.join("AGENTS.md"), "applied\n").unwrap();
            }
            ok()
        }),
    );
    let right = left.clone();
    let (_, id) = ready(home, &left);
    wait(|| !left.busy());
    left.accept_current(choice(home, &id)).unwrap();
    wait(|| !left.busy());
    fs::write(&file, "left edit\n").unwrap();
    let first = left.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert!(first.files[0].diff.contains("left edit"));
    fs::write(&file, "right edit\n").unwrap();
    let second = right.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert!(second.files[0].diff.contains("right edit"));
    assert_ne!(first.seen, second.seen);
    let seen = first.seen;
    let decision = if restore {
        Conflicts::Restore { seen }
    } else {
        Conflicts::Keep { seen }
    };
    let reply = left.undo(&id, decision);
    assert_eq!(
        fs::read_to_string(&file).ok().as_deref(),
        Some("right edit\n"),
        "{reply:?}"
    );
    assert!(
        !left.changes(&id).unwrap().is_empty(),
        "lost the outstanding backup: {reply:?}"
    );
    assert_eq!(reply.unwrap().conflicts(), second);
}

#[test]
fn another_windows_preview_cannot_authorize_deleting_a_newer_file() {
    confirm_from_an_older_window(true);
}

#[test]
fn another_windows_preview_cannot_authorize_forgetting_a_backup() {
    confirm_from_an_older_window(false);
}

pub(super) fn sql(reviews: &Reviews, stmt: &str) {
    reviews
        .work
        .store
        .with_connection(|db| {
            db.execute_batch(stmt)?;
            Ok(())
        })
        .unwrap();
}

#[test]
fn after_result_rollback_the_next_attempt_backs_up_unreported_files_afresh() {
    retry_after_rollback("applied");
}

#[test]
fn retry_does_not_claim_an_intervening_edit_as_a_successful_change() {
    retry_after_rollback("user wrote this before the retry");
}

fn retry_after_rollback(replacement: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("project/extra");
    let count = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |job, _, progress| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            if count.fetch_add(1, Ordering::SeqCst) == 1 {
                fs::write(job.task.folder.join("extra"), replacement).unwrap();
                progress(Progress {
                    kind: StepKind::Edit,
                    title: "edit".into(),
                    edited: vec!["extra".into()],
                });
                if replacement == "applied" {
                    return Ok(Answer {
                        text: "applied".into(),
                    });
                }
            }
            Ok(Answer {
                text: "NOT CHANGED: already correct".into(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    fs::write(&file, "old").unwrap();
    let input = || {
        let mut req = choice(home, &id);
        req.own_files = vec![file.clone()];
        req
    };
    sql(
        &reviews,
        "CREATE TRIGGER fail_finish BEFORE DELETE ON changes WHEN OLD.planned=0 BEGIN SELECT RAISE(ABORT, 'final save failed'); END;",
    );
    reviews.accept_current(input()).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::Other,
            ..
        }
    ));
    sql(&reviews, "DROP TRIGGER fail_finish;");
    assert!(reviews.changes(&id).unwrap().is_empty());
    fs::write(&file, "user wrote this before the retry").unwrap();
    assert!(reviews.changes(&id).unwrap().is_empty());
    reviews.accept_current(input()).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(fs::read_to_string(&file).unwrap(), replacement);
    if replacement == "user wrote this before the retry" {
        let status = reviews.suggestion(&id).unwrap().status;
        assert!(
            matches!(
                status,
                SuggestionStatus::Failed {
                    reason: FailureReason::NothingToChange,
                    ..
                }
            ),
            "{status:?}"
        );
        assert!(reviews.changes(&id).unwrap().is_empty());
        return;
    }
    let displayed = reviews.changes(&id).unwrap();
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "user wrote this before the retry",
        "{displayed:?}"
    );
}

#[test]
fn a_failed_edit_registration_does_not_discard_the_reported_files_original() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("project/extra");
    let reviews = open(
        home,
        Arc::new(|job, _, progress| {
            if job.task.kind == TaskKind::Change {
                fs::write(job.task.folder.join("extra"), "applied").unwrap();
                progress(Progress {
                    kind: StepKind::Edit,
                    title: "edit".into(),
                    edited: vec!["extra".into()],
                });
            }
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    fs::write(&file, "original").unwrap();
    let mut input = choice(home, &id);
    input.own_files = vec![file.clone()];
    sql(
        &reviews,
        "CREATE TRIGGER fail_registration BEFORE UPDATE OF reported ON changes BEGIN SELECT RAISE(ABORT, 'registration failed'); END;",
    );
    reviews.accept_current(input).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::Other,
            ..
        }
    ));
    assert_eq!(fs::read_to_string(&file).unwrap(), "applied");
    sql(&reviews, "DROP TRIGGER fail_registration;");
    let changes = reviews.changes(&id).unwrap();
    assert!(
        reviews.reopen(&id).is_err(),
        "unexpected reopen; changes: {changes:?}"
    );
    assert!(
        changes
            .iter()
            .any(|c| c.path == "extra" && c.diff.contains("original"))
    );
}

#[test]
fn a_partial_undo_commits_its_progress_before_reporting_the_failed_path() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Review {
                let mut result = answer();
                result["suggestions"][0]["project_files"] = serde_json::json!([
                    {"path":"a","change":"create"},
                    {"path":"sub/b","change":"remove"},
                    {"path":"z","change":"create"}
                ]);
                return Ok(Answer {
                    text: result.to_string(),
                });
            }
            fs::write(job.task.folder.join("a"), "generated").unwrap();
            fs::write(job.task.folder.join("z"), "untouched").unwrap();
            fs::remove_file(job.task.folder.join("sub/b")).unwrap();
            fs::remove_dir(job.task.folder.join("sub")).unwrap();
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    let sub = home.join("project/sub");
    let a = home.join("project/a");
    let b = sub.join("b");
    fs::create_dir(&sub).unwrap();
    fs::write(&b, "original").unwrap();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| !reviews.busy());
    let before = reviews.suggestion(&id).unwrap();
    assert!(
        matches!(reviews.undo(&id,Conflicts::Ask),Err(ReviewError::CannotUndo{path,..}) if path=="sub/b")
    );
    let after = reviews.suggestion(&id).unwrap();
    assert!(after.revision > before.revision);
    assert_eq!(after.updated, before.updated);
    assert!(!a.exists());
    drop(reviews);
    fs::create_dir(&sub).unwrap();
    fs::write(&a, "generated").unwrap();
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    let changes = reopened.changes(&id).unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].path, "sub/b");
    assert!(matches!(changes[0].undo, UndoState::Conflict { .. }));
    assert_eq!(changes[1].undo, UndoState::Ready);
    let pending = reopened.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(pending.files.len(), 1);
    assert_eq!(pending.files[0].path, "sub/b");
    assert_eq!(pending.safe, 1);
    assert!(
        reopened
            .undo(&id, Conflicts::Restore { seen: pending.seen })
            .unwrap()
            .is_reopened()
    );
    assert!(!home.join("project/z").exists());
    assert_eq!(fs::read(&a).unwrap(), b"generated");
    assert_eq!(fs::read(&b).unwrap(), b"original");
}

#[path = "registration.rs"]
mod registration;

#[test]
fn closing_waits_for_runner_and_recovers_edits_and_interrupted_status() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let stopped = Arc::new(AtomicBool::default());
    let flag = Arc::clone(&stopped);
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("AGENTS.md"), "applied").unwrap();
            wait(|| cancel.is_cancelled());
            flag.store(true, Ordering::SeqCst);
            Ok(Answer::default())
        }),
    );
    let (_, id) = ready(home, &reviews);
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| home.join("project/AGENTS.md").exists());
    drop(reviews);
    assert!(stopped.load(Ordering::SeqCst));
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::Interrupted,
            ..
        }
    ));
    reviews.undo(&id, Conflicts::Ask).unwrap();
    assert!(!home.join("project/AGENTS.md").exists());
}

#[test]
fn unfinished_database_backup_is_reconciled_on_next_open() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let _scope = scope();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    reviews
        .work
        .store
        .write(|book, tx| {
            let s = &mut book.entry(&id)?.suggestion;
            s.status = SuggestionStatus::Changing { step: None };
            change::backup(
                tx,
                &reading(home).roots,
                &choice(home, &id),
                &s.project_files,
            )
        })
        .unwrap();
    fs::write(home.join("project/AGENTS.md"), b"written").unwrap();
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(reviews.changes(&id).unwrap().len(), 1);
    assert!(matches!(
        reviews.accept_current(choice(home, &id)),
        Err(ReviewError::UndoFirst)
    ));
    let blocked = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(blocked.files.len(), 1);
    assert!(home.join("project/AGENTS.md").exists());
    assert!(
        reviews
            .undo(&id, Conflicts::Restore { seen: blocked.seen })
            .unwrap()
            .is_reopened()
    );
    assert!(!home.join("project/AGENTS.md").exists());
}

#[test]
fn recovering_a_pending_backup_does_not_claim_a_file_created_while_closed() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let _scope = scope();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    reviews
        .work
        .store
        .write(|book, tx| {
            let s = &mut book.entry(&id)?.suggestion;
            s.status = SuggestionStatus::Changing { step: None };
            change::backup(
                tx,
                &reading(home).roots,
                &choice(home, &id),
                &s.project_files,
            )
        })
        .unwrap();
    drop(reviews);
    let path = home.join("project/AGENTS.md");
    fs::write(&path, "my own new rule").unwrap();
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let blocked = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(blocked.files.len(), 1);
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let blocked = reviews
        .undo(&id, Conflicts::Restore { seen: blocked.seen })
        .unwrap()
        .conflicts();
    assert_eq!(blocked.files.len(), 1);
    assert!(
        reviews
            .undo(&id, Conflicts::Keep { seen: blocked.seen })
            .unwrap()
            .is_reopened()
    );
    assert_eq!(
        fs::read_to_string(&path).ok().as_deref(),
        Some("my own new rule")
    );
}

#[test]
fn running_out_of_database_pages_after_an_edit_keeps_it_recoverable() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("AGENTS.md"), "edited\n".repeat(65536)).unwrap();
            Ok(Answer::default())
        }),
    );
    let (_, id) = ready(home, &reviews);
    reviews
        .work
        .store
        .with_connection(|db| {
            let size: i64 = db.query_row("PRAGMA page_count", [], |row| row.get(0))?;
            db.pragma_update(None, "max_page_count", size + 32)?;
            Ok(())
        })
        .unwrap();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| {
        !matches!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Changing { .. }
        )
    });
    let path = home.join("project/AGENTS.md");
    assert!(path.exists());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed { .. }
    ));
    assert!(reviews.changes(&id).unwrap()[0].diff.contains("+edited"));
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed { .. }
    ));
    fs::write(&path, "later content").unwrap();
    assert!(
        reviews.changes(&id).unwrap()[0]
            .diff
            .contains("+later content")
    );
    let blocked = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(blocked.files.len(), 1);
    assert!(path.exists());
    assert!(
        reviews
            .undo(&id, Conflicts::Restore { seen: blocked.seen })
            .unwrap()
            .is_reopened()
    );
    assert!(!path.exists());
}

#[test]
fn shutdown_keeps_an_unreported_edit_undoable_and_the_edited_draft_out_of_pending() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let file = home.join("project/extra");
    let reviews = open(
        home,
        Arc::new(|job, cancel, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("extra"), "new").unwrap();
            wait(|| cancel.is_cancelled());
            Ok(Answer::default())
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let draft = reviews
        .update_draft(
            &id,
            reviews.suggestion(&id).unwrap().revision,
            crate::DraftAction::Edit {
                source: Reach::Project,
                changes: vec![Some("keep this wording".into())],
            },
            |_| Some(home.join("project")),
        )
        .unwrap();
    fs::write(&file, "old").unwrap();
    let mut input = choice(home, &id);
    input.own_files.push(file.clone());
    reviews.accept(input, &draft).unwrap();
    wait(|| fs::read_to_string(&file).is_ok_and(|text| text == "new"));
    reviews.stop();

    let previous = id.clone();
    let fresh = open(
        home,
        Arc::new(move |_, _, _| {
            let mut response = answer();
            response["suggestions"][0]["same_as"] = serde_json::json!(previous);
            Ok(Answer {
                text: response.to_string(),
            })
        }),
    );
    fresh
        .review(request(home, "project", &["another example"]))
        .unwrap();
    wait(|| !fresh.busy());
    let shown = fresh.suggestion(&id).unwrap();
    assert_eq!(shown.quotes.len(), 2);
    assert_eq!(shown.drafts, draft.drafts);
    assert_eq!(shown.project_files, draft.project_files);
    assert!(
        matches!(
            shown.status,
            SuggestionStatus::Failed {
                reason: FailureReason::Interrupted,
                ..
            }
        ),
        "{:?}",
        shown.status
    );
    assert!(fresh.reopen(&id).is_err());
    let changes = fresh.changes(&id).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "extra");
    assert!(matches!(changes[0].undo, UndoState::Conflict { .. }));
    let pending = fresh.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    assert!(
        fresh
            .undo(&id, Conflicts::Restore { seen: pending.seen })
            .unwrap()
            .is_reopened()
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "old");
    assert_eq!(fresh.suggestion(&id).unwrap().drafts, draft.drafts);
}

#[test]
fn unreported_files_are_checked_after_cancellation_interruption_or_timeout() {
    for reason in [
        FailureReason::Cancelled,
        FailureReason::Interrupted,
        FailureReason::TimedOut,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let reviews = open(
            home,
            Arc::new(move |job, cancel, _| {
                if job.task.kind == TaskKind::Review {
                    return ok();
                }
                let file = job.task.folder.join("extra");
                fs::remove_file(&file).unwrap();
                fs::create_dir(&file).unwrap();
                if reason == FailureReason::Cancelled {
                    wait(|| cancel.is_cancelled());
                    return Ok(Answer {
                        text: "NOT CHANGED: stopped".into(),
                    });
                }
                Err(RunFailure {
                    reason,
                    detail: String::new(),
                })
            }),
        );
        let (_, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        let mut input = choice(home, &id);
        let file = input.folder.join("extra");
        let other = input.folder.join("other");
        fs::write(&file, "old").unwrap();
        fs::write(&other, "unchanged").unwrap();
        input.own_files = vec![file.clone(), other.clone()];
        reviews.accept_current(input).unwrap();
        wait(|| file.is_dir());
        if reason == FailureReason::Cancelled {
            reviews.stop_change(&id);
        }
        wait(|| !reviews.busy());
        fs::write(&other, "later").unwrap();
        let changes = reviews.changes(&id).unwrap();
        assert_eq!(changes.len(), 1, "{reason:?}");
        assert_eq!(changes[0].path, "extra");
        assert!(!changes[0].ours);
        fs::remove_dir(&file).unwrap();
        fs::write(&file, "new").unwrap();
        let conflict = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
        assert_eq!(conflict.files.len(), 1);
        assert!(
            reviews
                .undo(
                    &id,
                    Conflicts::Restore {
                        seen: conflict.seen
                    }
                )
                .unwrap()
                .is_reopened()
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "old");
        assert_eq!(fs::read_to_string(other).unwrap(), "later");
    }
}
