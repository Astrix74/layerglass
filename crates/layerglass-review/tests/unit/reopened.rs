#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::model::DraftScope;

#[test]
fn reopening_a_rejection_after_a_recurrence_leaves_one_actionable_suggestion() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let earlier = Arc::new(Mutex::new(None::<String>));
    let original = earlier.clone();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            let mut response = answer();
            if let Some(id) = original.lock().unwrap().as_ref() {
                response["suggestions"][0]["same_as"] = serde_json::json!(id);
            }
            Ok(Answer {
                text: response.to_string(),
            })
        }),
    );
    let (place, first) = ready(home, &reviews);
    wait(|| !reviews.busy());
    reviews.reject(&first, 0, Reach::Project).unwrap();
    *earlier.lock().unwrap() = Some(first.clone());
    let round = |word: &str| {
        reviews.review(request(home, "project", &[word])).unwrap();
        wait(|| !reviews.busy());
    };
    round("second");
    let next = reviews.state(&place).suggestions[0].id.clone();
    assert_ne!(first, next);
    assert_eq!(reviews.work.store.read().entries[&next].first, first);
    let latest = reviews.state(&place).latest;
    assert_eq!(reviews.reopen(&first).unwrap(), next);
    assert_eq!(reviews.state(&place).latest, latest);
    assert!(reviews.suggestion(&first).is_none());
    assert_eq!(reviews.suggestion(&next).unwrap().quotes.len(), 2);
    round("third");
    let open: Vec<_> = reviews
        .state(&place)
        .suggestions
        .into_iter()
        .filter(|s| s.status == SuggestionStatus::Open)
        .map(|s| s.quotes.into_iter().map(|q| q.text).collect::<Vec<_>>())
        .collect();
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0].len(), 3);
}

#[test]
fn a_rejection_keeps_the_scope_that_the_card_showed() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    reviews.reject(&id, 0, Reach::Global).unwrap();
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    let rejected = reviews.suggestion(&id).unwrap();
    assert_eq!(rejected.status, SuggestionStatus::Rejected);
    assert_eq!(rejected.rejected_reach, Some(Reach::Global));
    assert_eq!(rejected.reach, Reach::Project);

    assert_eq!(reviews.reopen(&id).unwrap(), id);
    let returned = reviews.suggestion(&id).unwrap();
    assert_eq!(returned.rejected_reach, None);
    // After a switch, the draft has files for one scope only.
    let global = reviews
        .update_draft(&id, 0, DraftAction::Switch(DraftScope::Global), |_| None)
        .unwrap();
    assert!(matches!(
        reviews.reject(&id, global.revision, Reach::Project),
        Err(ReviewError::Unknown)
    ));
    reviews.reject(&id, global.revision, Reach::Global).unwrap();
}

/// Restoring a draft ties the suggestion to the draft's project, whatever scope the card shows when
/// the user rejects it.
#[test]
fn a_rejected_project_draft_stays_out_of_other_projects() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let sent = prompts.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            sent.lock().unwrap().push(job.prompt.to_owned());
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let restored = reviews
        .update_draft(&id, 0, DraftAction::Restore(1), |_| {
            Some(home.join("project"))
        })
        .unwrap();
    let separate = |project: &str| {
        reviews
            .review(request(home, project, &["unrelated"]))
            .unwrap();
        wait(|| !reviews.busy());
        assert!(!prompts.lock().unwrap().last().unwrap().contains(&id));
        assert_eq!(reviews.suggestion(&id).unwrap().quotes.len(), 1);
    };
    reviews
        .reject(&id, restored.revision, Reach::Global)
        .unwrap();
    separate("second");
    assert_eq!(reviews.reopen(&id).unwrap(), id);
    separate("third");
}

#[test]
fn undo_combines_a_hidden_recurrence_with_the_original_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Change {
                fs::write(job.task.folder.join("AGENTS.md"), "applied").unwrap();
            }
            ok()
        }),
    );
    let (place, first) = ready(home, &reviews);
    wait(|| !reviews.busy());
    reviews.accept_current(choice(home, &first)).unwrap();
    wait(|| !reviews.busy());
    reviews
        .work
        .store
        .write(|book, _| {
            book.entry(&first)?.suggestion.updated = 1;
            Ok(())
        })
        .unwrap();
    let mut req = request(home, "project", &["please use pnpm everywhere"]);
    req.automatic = true;
    reviews
        .set_schedule(
            &place,
            Some(crate::model::Schedule {
                hour: 8,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    reviews
        .work
        .store
        .write(|book, _| {
            book.schedules.get_mut(&place).unwrap().through = 1;
            Ok(())
        })
        .unwrap();
    reviews
        .review_planned(&due(&reviews, &place), |_| Ok(req))
        .unwrap();
    wait(|| !reviews.busy());
    let next = reviews
        .work
        .store
        .read()
        .entries
        .values()
        .find(|e| !e.visible && e.first == first)
        .unwrap()
        .suggestion
        .id
        .clone();
    assert_eq!(
        reviews.undo(&first, Conflicts::Ask).unwrap(),
        UndoResult::Reopened {
            suggestion: next.clone()
        }
    );
    assert!(!home.join("project/AGENTS.md").exists());
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    let state = reopened.state(&place);
    assert_eq!(state.suggestions.len(), 1);
    assert_eq!(state.suggestions[0].id, next);
    assert_eq!(state.suggestions[0].quotes.len(), 2);
    let latest = state.latest.unwrap();
    assert!(latest.added.is_empty() && latest.updated.is_empty());
    assert!(reopened.suggestion(&first).is_none());
}

#[test]
fn returning_a_suggestion_leaves_active_and_unfinished_changes_alone() {
    for status in [
        SuggestionStatus::Changing { step: None },
        SuggestionStatus::Failed {
            reason: FailureReason::Interrupted,
            detail: String::new(),
            files: vec![],
            files_known: true,
        },
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let reviews = open(home, Arc::new(|_, _, _| ok()));
        let (place, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        reviews.reject(&id, 0, Reach::Project).unwrap();
        reviews
            .review(request(home, "project", &["second"]))
            .unwrap();
        wait(|| !reviews.busy());
        let next = reviews.state(&place).suggestions[0].id.clone();
        reviews
            .work
            .store
            .write(|book, tx| {
                let _scope = scope();
                let s = &mut book.entry(&next)?.suggestion;
                s.status = status.clone();
                change::backup(
                    tx,
                    &reading(home).roots,
                    &choice(home, &next),
                    &s.project_files,
                )?;
                Ok(())
            })
            .unwrap();
        fs::write(home.join("project/AGENTS.md"), "partial").unwrap();
        reviews.reopen(&id).unwrap();
        assert_eq!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Open
        );
        assert_eq!(reviews.suggestion(&next).unwrap().status, status);
        assert_eq!(reviews.changes(&next).unwrap().len(), 1);
    }
}

#[test]
fn partial_changes_prevent_reopening_even_when_a_review_finds_the_issue_again() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            fs::write(job.task.folder.join("AGENTS.md"), "applied").unwrap();
            Err(RunFailure {
                reason: FailureReason::TimedOut,
                detail: "".into(),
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
    assert!(reviews.reopen(&id).is_err());
    let req = request(home, "another", &["pnpm again"]);
    reviews.review(req).unwrap();
    wait(|| {
        !reviews
            .work
            .active()
            .busy(layerglass_core::model::ToolId::Codex)
    });
    let retained = reviews.suggestion(&id).unwrap();
    assert_eq!(retained.quotes.len(), 2);
    assert!(matches!(retained.status, SuggestionStatus::Failed { .. }));
    assert_eq!(reviews.changes(&id).unwrap().len(), 1);
    reviews.undo(&id, Conflicts::Ask).unwrap();
    assert!(!home.join("project/AGENTS.md").exists());
}

#[test]
fn reopening_an_untouched_attempt_clears_backups_and_allows_retry() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    let path = home.join("project/AGENTS.md");
    fs::write(&path, "existing rule").unwrap();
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
                &[plan("AGENTS.md"), plan("absent")],
            )?;
            Ok(())
        })
        .unwrap();
    drop(reviews);
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            fs::write(job.task.folder.join("AGENTS.md"), "second attempt").unwrap();
            Ok(Answer::default())
        }),
    );
    assert!(reviews.changes(&id).unwrap().is_empty());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed {
            reason: FailureReason::Interrupted,
            ..
        }
    ));
    let count: i64 = reviews
        .work
        .store
        .with_connection(|db| {
            Ok(db.query_row(
                "SELECT count(*) FROM changes WHERE suggestion=?1",
                [&id],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(count, 0);
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    assert_eq!(fs::read_to_string(path).unwrap(), "existing rule");
}

#[test]
fn returning_a_suggestion_checks_the_originals_again_and_discards_backups_atomically() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    let path = home.join("project/AGENTS.md");
    let extra = home.join("project/extra.md");
    fs::write(&path, "original").unwrap();
    {
        let _scope = scope();
        reviews
            .work
            .store
            .write(|book, tx| {
                book.entry(&id)?.suggestion.status = SuggestionStatus::Changing { step: None };
                change::backup(
                    tx,
                    &reading(home).roots,
                    &choice(home, &id),
                    &[plan("AGENTS.md"), plan("extra.md")],
                )?;
                Ok(())
            })
            .unwrap();
    }
    fs::write(&path, "partial").unwrap();
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(reviews.changes(&id).unwrap().len(), 1);
    fs::write(&path, "original").unwrap();
    assert!(reviews.changes(&id).unwrap().is_empty());
    fs::write(&extra, "later edit").unwrap();
    assert!(matches!(reviews.reopen(&id), Err(ReviewError::Unknown)));
    assert_eq!(reviews.changes(&id).unwrap()[0].path, "extra.md");
    fs::remove_file(&extra).unwrap();
    let remaining = || {
        reviews
            .work
            .store
            .with_connection(|db| {
                Ok(db.query_row(
                    "SELECT count(*) FROM changes WHERE suggestion=?1",
                    [&id],
                    |row| row.get::<_, i64>(0),
                )?)
            })
            .unwrap()
    };
    assert_eq!(remaining(), 2);
    reviews.work.store.with_connection(|db|{
        db.execute_batch("CREATE TEMP TRIGGER reject_update BEFORE INSERT ON suggestions BEGIN SELECT RAISE(ABORT, 'cannot save'); END;")?;
        Ok(())
    }).unwrap();
    assert!(matches!(reviews.reopen(&id), Err(ReviewError::Store(_))));
    assert_eq!(remaining(), 2);
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed { .. }
    ));
    reviews
        .work
        .store
        .with_connection(|db| {
            db.execute_batch("DROP TRIGGER reject_update")?;
            Ok(())
        })
        .unwrap();
    reviews.reopen(&id).unwrap();
    assert_eq!(remaining(), 0);
    assert_eq!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Open
    );
    assert!(reviews.changes(&id).unwrap().is_empty());
    assert_eq!(fs::read(&path).unwrap(), b"original");
    assert!(!extra.exists());
}
