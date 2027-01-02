#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;

fn editor(home: &Path) -> (Arc<Reviews>, String, PathBuf) {
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("AGENTS.md"), "generated\n").unwrap();
            Ok(Answer {
                text: "updated".to_owned(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    (reviews, id, home.join("project/AGENTS.md"))
}

fn apply(reviews: &Arc<Reviews>, home: &Path, id: &str) {
    reviews.accept_current(choice(home, id)).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(id).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
}

#[test]
fn confirming_a_prior_restore_cannot_delete_a_file_from_a_new_acceptance() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (left, id, path) = editor(home);
    let right = left.clone();
    fs::write(&path, "first original\n").unwrap();
    apply(&left, home, &id);
    fs::write(&path, "my edit\n").unwrap();
    let stale = left.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert!(stale.files[0].diff.contains("-first original"));
    let current = right.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert!(
        right
            .undo(&id, Conflicts::Restore { seen: current.seen })
            .unwrap()
            .is_reopened()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "first original\n");
    fs::remove_file(&path).unwrap();
    apply(&right, home, &id);
    fs::write(&path, "my edit\n").unwrap();
    let reply = left
        .undo(
            &id,
            Conflicts::Restore {
                seen: stale.seen.clone(),
            },
        )
        .unwrap()
        .conflicts();
    assert_eq!(
        fs::read_to_string(&path).ok().as_deref(),
        Some("my edit\n"),
        "old restore returned {reply:?}"
    );
    assert_ne!(reply.seen, stale.seen);
    assert_eq!(reply.files.len(), 1);
    assert!(!reply.files[0].diff.contains("first original"));
}

#[test]
fn undo_cannot_delete_a_rule_the_user_created_while_the_tool_reported_no_change() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let started = Arc::new(AtomicBool::new(false));
    let entered = started.clone();
    let finish = Arc::new(AtomicBool::new(false));
    let done = finish.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            entered.store(true, Ordering::SeqCst);
            wait(|| done.load(Ordering::SeqCst));
            Ok(Answer {
                text: "NOT CHANGED: rule already present".into(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| started.load(Ordering::SeqCst));
    let path = home.join("project/AGENTS.md");
    assert!(!path.exists());
    fs::write(&path, "my own new rule").unwrap();
    finish.store(true, Ordering::SeqCst);
    wait(|| !reviews.busy());
    let status = reviews.suggestion(&id).unwrap().status;
    let result = reviews.undo(&id, Conflicts::Ask);
    assert_eq!(
        fs::read_to_string(&path).ok().as_deref(),
        Some("my own new rule"),
        "status={status:?}, undo={result:?}"
    );
    assert!(
        matches!(status, SuggestionStatus::Failed {reason: FailureReason::NothingToChange, detail, files, files_known:true} if detail == "rule already present" && files.is_empty())
    );
    let pending = result.unwrap().conflicts();
    assert_eq!(pending.files.len(), 1);
    assert!(pending.files[0].diff.contains("my own new rule"));
    assert!(matches!(
        reviews.accept_current(choice(home, &id)),
        Err(ReviewError::UndoFirst)
    ));
    assert!(
        reviews
            .undo(&id, Conflicts::Keep { seen: pending.seen })
            .unwrap()
            .is_reopened()
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "my own new rule");
}

#[test]
fn a_reported_edit_is_verified_even_when_the_answer_says_nothing_changed() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, progress| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("AGENTS.md"), "generated").unwrap();
            progress(Progress {
                kind: StepKind::Edit,
                title: "updated".into(),
                edited: vec!["AGENTS.md".into()],
            });
            Ok(Answer {
                text: "NOT CHANGED: no further changes".into(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    apply(&reviews, home, &id);
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert!(!home.join("project/AGENTS.md").exists());
}

fn fail_after_restoring(home: &Path) -> (String, PathBuf) {
    let (reviews, id, path) = editor(home);
    apply(&reviews, home, &id);
    recovery::sql(
        &reviews,
        "CREATE TEMP TRIGGER no_result BEFORE UPDATE ON suggestions
        WHEN NOT EXISTS(SELECT 1 FROM changes)
        BEGIN SELECT RAISE(ABORT,'cannot commit the new status'); END;",
    );
    let first = reviews.undo(&id, Conflicts::Ask);
    assert!(matches!(first, Err(ReviewError::Store(_))), "{first:?}");
    assert!(!path.exists());
    reviews.stop();
    (id, path)
}

#[test]
fn an_undo_commit_error_does_not_allow_deleting_a_recreated_file() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (id, path) = fail_after_restoring(home);
    fs::write(&path, "generated\n").unwrap();
    let next = open(home, Arc::new(|_, _, _| unreachable!()));
    let reply = next.undo(&id, Conflicts::Ask);
    assert_eq!(
        fs::read_to_string(&path).ok().as_deref(),
        Some("generated\n"),
        "{reply:?}"
    );
    assert_eq!(reply.unwrap().conflicts().files.len(), 1);
}

#[test]
fn reopening_after_restoring_every_file_finishes_the_undo() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (id, _) = fail_after_restoring(home);
    let next = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(next.suggestion(&id).unwrap().status, SuggestionStatus::Open);
    assert!(next.changes(&id).unwrap().is_empty());
    let count: i64 = next
        .work
        .store
        .with_connection(|db| Ok(db.query_row("SELECT count(*) FROM changes", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn failing_to_mark_an_undo_never_touches_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (reviews, id, path) = editor(home);
    apply(&reviews, home, &id);
    recovery::sql(
        &reviews,
        "CREATE TEMP TRIGGER no_marker BEFORE UPDATE OF verified ON changes
        BEGIN SELECT RAISE(ABORT,'no space for marker'); END;",
    );
    assert!(matches!(
        reviews.undo(&id, Conflicts::Ask),
        Err(ReviewError::Store(_))
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), "generated\n");
    assert_eq!(reviews.changes(&id).unwrap()[0].undo, UndoState::Ready);
}

#[test]
fn reopening_after_the_first_commit_asks_before_writing_any_file() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (reviews, id, path) = editor(home);
    apply(&reviews, home, &id);
    let plan = reviews
        .work
        .store
        .write(|_, tx| change::prepare_undo(tx, &id, Conflicts::Ask, &reviews.conflict_seed))
        .unwrap();
    assert!(matches!(plan, change::Undo::Ready(_)));
    drop(plan);
    reviews.stop();
    let next = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(matches!(
        next.suggestion(&id).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    let pending = next.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(pending.files.len(), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "generated\n");
}

#[test]
fn reopening_after_a_partial_undo_commit_error_asks_only_about_the_remaining_file() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Review {
                let mut result = answer();
                result["suggestions"][0]["project_files"] = serde_json::json!([
                    {"path":"a","change":"create"},
                    {"path":"b","change":"create"}
                ]);
                return Ok(Answer {
                    text: result.to_string(),
                });
            }
            for path in ["a", "b"] {
                fs::write(job.task.folder.join(path), "generated").unwrap();
            }
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    apply(&reviews, home, &id);
    recovery::sql(
        &reviews,
        "CREATE TEMP TRIGGER no_progress BEFORE DELETE ON changes
        BEGIN SELECT RAISE(ABORT,'cannot record restoration'); END;",
    );
    assert!(matches!(
        reviews.undo(&id, Conflicts::Ask),
        Err(ReviewError::Store(_))
    ));
    assert!(!home.join("project/a").exists());
    reviews.stop();
    let next = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(matches!(
        next.suggestion(&id).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    let pending = next.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(pending.files.len(), 1);
    assert_eq!(pending.files[0].path, "b");
    assert_eq!(
        fs::read_to_string(home.join("project/b")).unwrap(),
        "generated"
    );
    assert!(
        next.undo(&id, Conflicts::Restore { seen: pending.seen })
            .unwrap()
            .is_reopened()
    );
    assert!(!home.join("project/b").exists());
    assert_eq!(next.suggestion(&id).unwrap().status, SuggestionStatus::Open);
}

#[test]
fn changed_files_report_their_origin_and_whether_later_edits_are_present() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let (reviews, id, path) = editor(home);
    let initial = reviews.suggestion(&id).unwrap().revision;
    apply(&reviews, home, &id);
    let done = reviews.suggestion(&id).unwrap();
    assert!(done.revision > initial);
    assert!(
        matches!(done.status,SuggestionStatus::Changed{files,files_known:true,..} if files == ["AGENTS.md"])
    );
    let file = reviews.changes(&id).unwrap().remove(0);
    assert_eq!(file.before, crate::model::FileBefore::Missing);
    assert!(file.ours);
    fs::write(&path, "later").unwrap();
    assert!(!reviews.changes(&id).unwrap()[0].ours);
    fs::write(&path, "generated\n").unwrap();
    reviews.undo(&id, Conflicts::Ask).unwrap();
    assert!(reviews.suggestion(&id).unwrap().revision > done.revision);
    fs::write(&path, "original").unwrap();
    apply(&reviews, home, &id);
    assert_eq!(
        reviews.changes(&id).unwrap()[0].before,
        crate::model::FileBefore::Existing
    );
    reviews.stop();
    assert!(reviews.changes(&id).is_err());
}

#[test]
fn undo_reopens_a_suggestion_when_the_retry_restored_every_original() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let retry = AtomicBool::new(false);
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            let file = job.task.folder.join("AGENTS.md");
            if retry.swap(true, Ordering::SeqCst) {
                fs::write(file, "before").unwrap();
                return ok();
            }
            fs::write(file, "partial").unwrap();
            Err(RunFailure {
                reason: FailureReason::Other,
                detail: String::new(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let file = home.join("project/AGENTS.md");
    fs::write(&file, "before").unwrap();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(fs::read_to_string(&file).unwrap(), "partial");
    apply(&reviews, home, &id);
    assert_eq!(fs::read_to_string(&file).unwrap(), "before");
    assert!(reviews.changes(&id).unwrap().is_empty());
    fs::write(&file, "later").unwrap();
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert_eq!(fs::read_to_string(file).unwrap(), "later");
    assert_eq!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Open
    );
}
