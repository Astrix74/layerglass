#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::fixture::*;
use crate::model::{
    Conflicts, PendingCount, RunState, Suggestion, SuggestionStatus, UndoResult, UndoState,
};
use layerglass_core::{
    agents::{Answer, Progress, RunFailure, TaskKind},
    model::{FailureReason, StepKind},
};
use std::{
    fs,
    sync::{
        Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
#[path = "applied.rs"]
mod applied;
#[path = "plans.rs"]
mod plans;
#[path = "queue.rs"]
mod queue;
#[path = "recovery.rs"]
mod recovery;
#[path = "reopened.rs"]
mod reopened;
#[path = "retry.rs"]
mod retry;
#[path = "review_flow.rs"]
mod review_flow;

#[path = "dialogue.rs"]
mod dialogue;
#[path = "schedule.rs"]
mod schedule;
#[path = "undo.rs"]
mod undo;

fn wait(until: impl Fn() -> bool) {
    let start = Instant::now();
    while !until() {
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(2));
    }
}

fn open(home: &Path, runner: Arc<Runner>) -> Arc<Reviews> {
    Reviews::with_runner(&home.join("app"), reading(home), runner).unwrap()
}

fn due(reviews: &Reviews, place: &ReviewPlace) -> crate::model::PlannedReview {
    reviews
        .planned()
        .into_iter()
        .find(|plan| &plan.place == place)
        .unwrap()
}

fn ready(home: &Path, reviews: &Arc<Reviews>) -> (ReviewPlace, String) {
    let req = request(home, "project", &["pnpm"]);
    let place = req.place.clone();
    let session = req.sessions[0].0.id.clone();
    reviews.review(req).unwrap();
    wait(|| {
        reviews
            .state(&place)
            .suggestions
            .iter()
            .any(|s| s.quotes.iter().any(|q| q.session.id == session))
    });
    let id = reviews.state(&place).suggestions[0].id.clone();
    (place, id)
}

fn choice(home: &Path, id: &str) -> Acceptance {
    let mut input = acceptance(home);
    input.suggestion = id.to_string();
    input
}

fn ok() -> Result<Answer, RunFailure> {
    Ok(Answer {
        text: answer().to_string(),
    })
}

#[test]
fn two_windows_share_one_decision_and_cancelled_partial_edits_are_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, cancel, progress| {
            if job.task.kind == TaskKind::Review {
                assert_eq!(job.limit.as_secs(), 1800);
                assert!(job.schema.is_some());
                return ok();
            }
            assert_eq!(job.limit.as_secs(), 900);
            assert!(job.schema.is_none());
            assert!(job.prompt.starts_with(layerglass_core::agents::MARKER));
            fs::write(job.task.folder.join("AGENTS.md"), "edited").unwrap();
            fs::write(job.task.folder.join("extra"), "more").unwrap();
            progress(Progress {
                kind: StepKind::Edit,
                title: "API_KEY=synthetic_password".into(),
                edited: vec!["extra".into()],
            });
            wait(|| cancel.is_cancelled());
            Err(RunFailure {
                reason: FailureReason::Cancelled,
                detail: "".into(),
            })
        }),
    );
    let (place, id) = ready(home, &reviews);
    let barrier = Barrier::new(2);
    thread::scope(|s| {
        let decide = || {
            barrier.wait();
            reviews.accept_current(choice(home, &id))
        };
        let a = s.spawn(decide);
        let b = s.spawn(decide);
        assert_ne!(a.join().unwrap().is_ok(), b.join().unwrap().is_ok());
    });
    assert!(reviews.reject(&id, 0, Reach::Project).is_err());
    wait(|| {
        matches!(
            &reviews.state(&place).suggestions[0].status,
            SuggestionStatus::Changing { step: Some(_) }
        )
    });
    assert!(!format!("{:?}", reviews.state(&place)).contains("synthetic_password"));
    reviews.stop_change(&id);
    wait(|| {
        matches!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Failed {
                reason: FailureReason::Cancelled,
                ..
            }
        )
    });
    let changed = reviews.changes(&id).unwrap();
    assert!(matches!(reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed{files,files_known:true,..} if files == ["AGENTS.md"]));
    assert_eq!(changed.len(), 2);
    assert!(changed.iter().any(|f| f.undo == UndoState::NoBackup));
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    reviews.undo(&id, Conflicts::Ask).unwrap();
    assert!(!home.join("project/AGENTS.md").exists());
    assert!(home.join("project/extra").exists());
    assert_eq!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Open
    );
    assert!(reviews.changes(&id).unwrap().is_empty());
    let pending = PendingCount {
        tool: place.tool,
        setup: place.setup.clone(),
        count: 1,
    };
    assert_eq!(reviews.pending(), std::slice::from_ref(&pending));
    let revision = reviews.suggestion(&id).unwrap().revision;
    reviews.reject(&id, revision, Reach::Project).unwrap();
    assert!(reviews.pending().is_empty());
    reviews.reopen(&id).unwrap();
    assert_eq!(reviews.pending(), [pending]);
    assert!(reviews.reopen(&id).is_err());
}

#[test]
fn tool_failures_are_masked_and_unreadable_result_has_its_own_reason() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.folder.ends_with("malformed") {
                return Ok(Answer {
                    text: "not json".into(),
                });
            }
            Err(RunFailure {
                reason: FailureReason::SignedOut,
                detail: "API_KEY=synthetic_secret".into(),
            })
        }),
    );
    for (name, reason) in [
        ("project", FailureReason::SignedOut),
        ("malformed", FailureReason::Unreadable),
    ] {
        let req = request(home, name, &["hello"]);
        let place = req.place.clone();
        reviews.review(req).unwrap();
        wait(|| !reviews.work.active().busy(place.tool));
        let state = reviews.state(&place);
        assert!(matches!(state.runs[0].state,RunState::Failed{reason:r,..} if r==reason));
        assert!(!format!("{state:?}").contains("synthetic_secret"));
    }
    drop(reviews);
    let bytes = fs::read(home.join("app/improve.sqlite")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("synthetic_secret"));
}

#[test]
fn global_dotfile_link_adds_only_the_actual_folder_and_undo_preserves_link() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let request = request(&home, "project", &["pnpm"]);
    let place = request.place.clone();
    let dotfiles = home.join("dotfiles");
    fs::create_dir(&dotfiles).unwrap();
    let target = dotfiles.join("guide.md");
    fs::write(&target, b"original").unwrap();
    let link = home.join(".codex/AGENTS.md");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let reviews = open(
        &home,
        Arc::new(move |job, _, _| {
            if job.task.kind == TaskKind::Review {
                return ok();
            }
            assert_eq!(job.task.also, std::slice::from_ref(&dotfiles));
            assert_eq!(job.task.folder, job.agent.home);
            fs::write(job.task.folder.join("AGENTS.md"), b"applied").unwrap();
            Ok(Answer {
                text: "API_KEY=synthetic_secret".into(),
            })
        }),
    );
    reviews.review(request).unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    let s = reviews.state(&place).suggestions.remove(0);
    assert_eq!(s.global_files.len(), 1);
    let mut acceptance = choice(&home, &s.id);
    acceptance.folder = acceptance.agent.home.clone();
    acceptance.reach = Reach::Global;
    reviews.accept_current(acceptance).unwrap();
    wait(|| {
        !matches!(
            reviews.suggestion(&s.id).unwrap().status,
            SuggestionStatus::Changing { .. }
        )
    });
    assert!(matches!(
        reviews.suggestion(&s.id).unwrap().status,
        SuggestionStatus::Changed { .. }
    ));
    assert!(!format!("{:?}", reviews.state(&place)).contains("synthetic_secret"));
    reviews.undo(&s.id, Conflicts::Ask).unwrap();
    assert_eq!(fs::read(target).unwrap(), b"original");
    assert!(link.is_symlink());
}

#[test]
fn only_the_two_backup_versions_keep_unmasked_file_content() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            assert!(!job.prompt.contains("synthetic_value"));
            if job.task.kind == TaskKind::Review {
                let mut result = answer();
                result["suggestions"][0]["why"] = serde_json::json!("API_KEY=synthetic_value");
                return Ok(Answer {
                    text: result.to_string(),
                });
            }
            fs::write(
                job.task.folder.join("AGENTS.md"),
                "API_KEY=synthetic_value_after\n",
            )
            .unwrap();
            Ok(Answer {
                text: "API_KEY=synthetic_value".into(),
            })
        }),
    );
    let req = request(home, "project", &["API_KEY=synthetic_value"]);
    let place = req.place.clone();
    let path = home.join("project/AGENTS.md");
    fs::write(&path, "API_KEY=synthetic_value_before\r\n").unwrap();
    reviews.review(req).unwrap();
    wait(|| !reviews.work.active().busy(place.tool));
    let id = reviews.state(&place).suggestions[0].id.clone();
    reviews.accept_current(choice(home, &id)).unwrap();
    wait(|| {
        !matches!(
            reviews.suggestion(&id).unwrap().status,
            SuggestionStatus::Changing { .. }
        )
    });
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    reviews
        .work
        .store
        .with_connection(|db| {
            for query in [
                "SELECT record FROM reviews",
                "SELECT record FROM suggestions",
                "SELECT difference FROM changes",
            ] {
                let text: String = db.query_row(query, [], |row| row.get(0))?;
                assert!(!text.contains("synthetic_value"), "{query}");
            }
            let (before, after): (Vec<u8>, Vec<u8>) =
                db.query_row("SELECT before,after FROM changes", [], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
            assert_eq!(before, b"API_KEY=synthetic_value_before\r\n");
            assert_eq!(after, b"API_KEY=synthetic_value_after\n");
            Ok(())
        })
        .unwrap();
    reviews.undo(&id, Conflicts::Ask).unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        b"API_KEY=synthetic_value_before\r\n"
    );
}

#[test]
fn suggestions_outside_the_shown_scope_are_counted_by_tool_and_setup() {
    let temp = tempfile::tempdir().unwrap();
    let reviews = open(temp.path(), Arc::new(|_, _, _| ok()));
    let (project, id) = ready(temp.path(), &reviews);
    let elsewhere = |place: &ReviewPlace| reviews.state(place).elsewhere;
    let machine = ReviewPlace {
        project: None,
        ..project.clone()
    };
    let another = ReviewPlace {
        project: Some("another".into()),
        ..project.clone()
    };
    let setup = ReviewPlace {
        setup: "another".into(),
        ..machine.clone()
    };
    assert!(elsewhere(&project).is_empty());
    assert!(elsewhere(&machine).is_empty());
    for place in [&another, &setup] {
        let expected = PendingCount {
            tool: project.tool,
            setup: project.setup.clone(),
            count: 1,
        };
        assert_eq!(elsewhere(place), [expected]);
    }
    reviews.reject(&id, 0, Reach::Project).unwrap();
    assert!(elsewhere(&another).is_empty());
}

impl Reviews {
    fn accept_current(self: &Arc<Self>, input: Acceptance) -> Result<(), ReviewError> {
        let shown = self
            .suggestion(&input.suggestion)
            .ok_or(ReviewError::Unknown)?;
        self.accept(input, &shown)
    }
}

#[test]
fn accepting_rechecks_the_selected_plan_before_queueing() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            assert!(matches!(job.task.kind, TaskKind::Review));
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let seen = reviews.suggestion(&id).unwrap();
    let mut global = choice(home, &id);
    global.reach = Reach::Global;
    global.folder = global.agent.home.clone();
    let mut stale = seen.clone();
    stale.global_files[0].change.push_str("New global change");
    assert!(matches!(
        reviews.accept(global, &stale),
        Err(ReviewError::SuggestionChanged)
    ));
    for i in 0..3 {
        let mut stale = seen.clone();
        match i {
            0 => stale.project_files[0].change.push_str("Different change"),
            1 => stale.project_files[0].path = "elsewhere".into(),
            _ => stale.project = None,
        }
        assert!(matches!(
            reviews.accept(choice(home, &id), &stale),
            Err(ReviewError::SuggestionChanged)
        ));
        assert!(!reviews.busy());
        assert_eq!(reviews.suggestion(&id).unwrap(), seen);
    }
}

impl UndoResult {
    fn conflicts(self) -> crate::model::UndoConflicts {
        let Self::Conflicts { conflicts } = self else {
            panic!("undo should ask the user first")
        };
        conflicts
    }

    fn is_reopened(&self) -> bool {
        matches!(self, Self::Reopened { .. })
    }
}
