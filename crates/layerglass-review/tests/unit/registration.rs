#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;

fn original_count(reviews: &Reviews, id: &str) -> i64 {
    reviews
        .work
        .store
        .with_connection(|db| {
            Ok(db.query_row(
                "SELECT count(*) FROM changes WHERE suggestion=?1 AND before=?2",
                (id, b"original rule\n".as_slice()),
                |row| row.get(0),
            )?)
        })
        .unwrap()
}

#[test]
fn the_same_rule_reported_with_different_case_must_keep_its_backup() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, progress| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("agents.override.md"), "tool edit\n").unwrap();
            progress(Progress {
                kind: StepKind::Edit,
                title: "edit rules".into(),
                edited: vec!["agents.override.md".into()],
            });
            Ok(Answer {
                text: "done".into(),
            })
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let rule = home.join("project/AGENTS.override.md");
    fs::write(&rule, "original rule\n").unwrap();
    if !home.join("project/agents.override.md").exists() {
        return;
    }
    assert_eq!(
        fs::read_to_string(home.join("project/agents.override.md")).unwrap(),
        "original rule\n"
    );
    let mut input = choice(home, &id);
    input.own_files.push(rule.clone());
    reviews.accept_current(input).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(fs::read_to_string(&rule).unwrap(), "tool edit\n");
    assert_eq!(
        original_count(&reviews, &id),
        1,
        "{:?}",
        reviews.changes(&id).unwrap()
    );
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert_eq!(fs::read_to_string(rule).unwrap(), "original rule\n");
}

fn failed_edit(home: &Path, edit_plan: bool) -> (Arc<Reviews>, String, PathBuf) {
    let slot = Arc::new(std::sync::OnceLock::<std::sync::Weak<Reviews>>::new());
    let during = slot.clone();
    let attempt = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |job, _, progress| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            if attempt.fetch_add(1, Ordering::SeqCst) == 0 {
                if edit_plan {
                    fs::write(job.task.folder.join("AGENTS.md"), "planned edit\n").unwrap();
                }
                fs::write(job.task.folder.join("extra"), "tool edit\n").unwrap();
                sql(
                    &during.get().unwrap().upgrade().unwrap(),
                    "PRAGMA query_only = ON;",
                );
                progress(Progress {
                    kind: StepKind::Edit,
                    title: "edited extra".into(),
                    edited: vec!["extra".into()],
                });
            }
            Ok(Answer {
                text: "done".into(),
            })
        }),
    );
    slot.set(Arc::downgrade(&reviews)).unwrap();
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let extra = home.join("project/extra");
    fs::write(&extra, "original rule\n").unwrap();
    let mut input = choice(home, &id);
    input.own_files.push(extra.clone());
    reviews.accept_current(input).unwrap();
    wait(|| !reviews.busy());
    sql(&reviews, "PRAGMA query_only = OFF;");
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed { .. }
    ));
    assert_eq!(fs::read_to_string(&extra).unwrap(), "tool edit\n");
    assert_eq!(original_count(&reviews, &id), 1);
    (reviews, id, extra)
}

#[test]
fn reopening_after_both_registration_writes_fail_keeps_the_actual_edit_recoverable() {
    let temp = tempfile::tempdir().unwrap();
    let (reviews, id, extra) = failed_edit(temp.path(), false);
    let visible = reviews.changes(&id).unwrap();
    assert_eq!(visible.len(), 1);
    assert!(matches!(visible[0].undo, UndoState::Conflict { .. }));
    let result = reviews.reopen(&id);
    assert_eq!(fs::read_to_string(extra).unwrap(), "tool edit\n");
    assert_eq!(
        original_count(&reviews, &id),
        1,
        "changes={visible:?}, reopen={result:?}"
    );
    assert!(result.is_err());
}

#[test]
fn retrying_after_both_registration_writes_fail_cannot_replace_the_original() {
    let temp = tempfile::tempdir().unwrap();
    let (reviews, id, extra) = failed_edit(temp.path(), false);
    let mut retry = choice(temp.path(), &id);
    retry.own_files.push(extra.clone());
    let result = reviews.accept_current(retry);
    assert!(matches!(result, Err(ReviewError::UndoFirst)));
    wait(|| !reviews.busy());
    assert_eq!(fs::read_to_string(extra).unwrap(), "tool edit\n");
    assert_eq!(original_count(&reviews, &id), 1, "retry={result:?}");
}

#[test]
fn undoing_the_visible_plan_after_both_writes_fail_does_not_forget_an_extra_edit() {
    let temp = tempfile::tempdir().unwrap();
    let (reviews, id, extra) = failed_edit(temp.path(), true);
    let conflicts = reviews.undo(&id, Conflicts::Ask).unwrap().conflicts();
    assert_eq!(conflicts.files.len(), 2);
    assert!(
        conflicts
            .files
            .iter()
            .any(|file| file.path == "extra" && file.diff.contains("original rule"))
    );
    assert_eq!(fs::read_to_string(&extra).unwrap(), "tool edit\n");
    assert_eq!(original_count(&reviews, &id), 1);
    assert!(
        reviews
            .undo(
                &id,
                Conflicts::Restore {
                    seen: conflicts.seen
                }
            )
            .unwrap()
            .is_reopened()
    );
    assert_eq!(fs::read_to_string(&extra).unwrap(), "original rule\n");
    assert!(!temp.path().join("project/AGENTS.md").exists());
}

#[test]
fn returning_directly_after_failed_registration_rechecks_the_unreported_edit() {
    let temp = tempfile::tempdir().unwrap();
    let (reviews, id, _) = failed_edit(temp.path(), false);
    assert!(matches!(reviews.reopen(&id), Err(ReviewError::Unknown)));
    assert_eq!(original_count(&reviews, &id), 1);
    assert_eq!(reviews.changes(&id).unwrap()[0].path, "extra");
}

#[test]
fn another_failed_save_does_not_clear_pending_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let (reviews, id, _) = failed_edit(temp.path(), false);
    sql(&reviews, "PRAGMA query_only=ON");
    assert!(matches!(reviews.reopen(&id), Err(ReviewError::Store(_))));
    sql(&reviews, "PRAGMA query_only=OFF");
    let edited = reviews.changes(&id).unwrap();
    assert_eq!(edited.len(), 1);
    assert_eq!(edited[0].path, "extra");
    assert!(matches!(edited[0].undo, UndoState::Conflict { .. }));
}
