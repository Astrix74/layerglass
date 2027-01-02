use super::*;
use crate::DraftAction;

#[test]
fn later_reviews_cannot_introduce_a_global_target_missing_from_the_original() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let calls = AtomicUsize::new(0);
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            let mut row = answer();
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                row["suggestions"][0]["global_files"] = json!([]);
            } else {
                row["suggestions"][0]["reach"] = json!("global");
            }
            result(row)
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    reviews
        .review(request(home, "project", &["new evidence"]))
        .unwrap();
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    assert_eq!(shown.quotes.len(), 2);
    assert!(shown.global_files.is_empty());
    assert!(
        reviews
            .update_draft(
                &id,
                shown.revision,
                DraftAction::Switch(DraftScope::Global),
                |_| None
            )
            .is_err()
    );
    assert!(reviews.send_message(adjustment(home, shown, None)).is_err());
}

#[test]
fn a_crash_after_registration_keeps_the_message_and_releases_the_suggestion() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    for status in [TurnStatus::Queued, TurnStatus::Running { step: None }] {
        let reviews = open(home, Arc::new(|_, _, _| ok()));
        let (_, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        reviews
            .work
            .store
            .write(|book, _| {
                book.entry(&id)?.suggestion.turns = vec![crate::model::DialogueTurn {
                    number: 1,
                    message: "please explain".into(),
                    scope: None,
                    sent: 123,
                    status,
                }];
                Ok(())
            })
            .unwrap();
        drop(reviews);
        let reviews = open(home, Arc::new(|_, _, _| result(adjusted())));
        let s = reviews.suggestion(&id).unwrap();
        assert!(matches!(
            s.turns[0].status,
            TurnStatus::Failed {
                reason: FailureReason::Interrupted,
                ..
            }
        ));
        assert_eq!(s.turns[0].message, "please explain");
        let after = send(&reviews, adjustment(home, s, Some("project"))).unwrap();
        assert_eq!(after.turns[1].number, 2);
    }
}

#[test]
fn failed_reply_transaction_does_not_publish_the_draft_or_block_retry() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                ok()
            } else {
                result(adjusted())
            }
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    reviews.work.store.with_connection(|db|{
        db.execute_batch("CREATE TRIGGER reject_answer BEFORE UPDATE ON suggestions WHEN NEW.record LIKE '%Answered%' BEGIN SELECT RAISE(ABORT,'stop'); END;")?;
        Ok(())
    }).unwrap();
    let failed = send(&reviews, adjustment(home, shown.clone(), Some("project"))).unwrap();
    assert!(matches!(failed.turns[0].status, TurnStatus::Failed { .. }));
    assert_eq!(failed.drafts, shown.drafts);
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| result(adjusted())));
    reviews
        .work
        .store
        .with_connection(|db| {
            db.execute_batch("DROP TRIGGER reject_answer")?;
            Ok(())
        })
        .unwrap();
    let after = send(&reviews, adjustment(home, failed, Some("project"))).unwrap();
    assert!(matches!(
        after.turns[1].status,
        TurnStatus::Answered { draft: Some(2), .. }
    ));
}

#[test]
fn a_queued_turn_can_be_cancelled_without_starting_the_tool() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let start = Arc::new(AtomicBool::new(false));
    let running = start.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            assert_eq!(job.schema, Some(crate::material::SCHEMA));
            if running.swap(true, Ordering::SeqCst) {
                wait(|| cancel.is_cancelled());
            }
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    let run = reviews
        .review(request(home, "project", &["later"]))
        .unwrap();
    let number = reviews
        .send_message(adjustment(home, shown.clone(), Some("project")))
        .unwrap();
    assert!(matches!(
        reviews.suggestion(&id).unwrap().turns[0].status,
        TurnStatus::Queued
    ));
    assert!(matches!(
        reviews.update_draft(&id, shown.revision, DraftAction::Restore(1), |_| None),
        Err(ReviewError::Busy)
    ));
    assert!(reviews.cancel_message(&id, number));
    wait(|| {
        matches!(
            reviews.suggestion(&id).unwrap().turns[0].status,
            TurnStatus::Failed {
                reason: FailureReason::Cancelled,
                ..
            }
        )
    });
    assert!(reviews.dismiss(&run));
    wait(|| !reviews.busy());
    assert_eq!(reviews.suggestion(&id).unwrap().drafts, shown.drafts);
}
