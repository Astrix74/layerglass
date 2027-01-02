#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod test_mac;

use layerglass_app::{Core, ImproveError};
use layerglass_core::model::FailureReason;
use layerglass_review::model::{ReviewPlace, RunState, Schedule, SessionProblem};
use layerglass_review::{ReviewError, model::Conflicts};
use std::sync::Arc;
use test_mac::{LocalVolumes, Mac};

fn utc(millis: i64) -> String {
    let mut days = millis / 86_400_000;
    let mut year = 1970;
    let leap = |year: i64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    while days >= 365 + i64::from(leap(year)) {
        days -= 365 + i64::from(leap(year));
        year += 1;
    }
    let mut month = 1;
    for length in [
        31,
        28 + i64::from(leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        days + 1,
        millis / 3_600_000 % 24,
        millis / 60_000 % 60,
        millis / 1000 % 60,
        millis % 1000
    )
}

#[test]
fn planned_reads_only_updated_sessions_and_reports_missing_program_across_restarts() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let cwd = mac.path("project");
    mac.home("project/CLAUDE.md", "rule");
    let row = |time: &str| {
        serde_json::json!({"type":"user","cwd":cwd,"timestamp":time,"message":{"role":"user","content":"try again"}}).to_string()+"\n"
    };
    mac.home(
        ".claude/projects/demo/11111111-0000.jsonl",
        &row("2010-01-01T08:00:00Z"),
    );
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let setup = snapshot.report().tools[0].setups[0].id.clone();
    let place = ReviewPlace {
        tool: snapshot.report().tools[0].id,
        setup,
        project: None,
    };
    let improve = core.improve().unwrap();
    let schedule = Schedule {
        hour: 11,
        weekday: Some(1),
    };
    improve
        .set_schedule(place.clone(), Some(schedule), Some("second".into()))
        .unwrap();
    let first = improve.planned()[0].last;
    let reply = serde_json::json!({"type":"assistant","timestamp":"2090-01-01T08:00:00Z","cwd":cwd,"message":{"role":"assistant","content":"done"}});
    mac.home(
        ".claude/projects/demo/11111111-0000.jsonl",
        &format!("{}{}\n", row("2010-01-01T08:00:00Z"), reply),
    );
    std::thread::sleep(std::time::Duration::from_millis(3));
    assert_eq!(
        improve
            .review_planned(snapshot.clone(), improve.planned().remove(0))
            .unwrap(),
        None
    );
    assert!(improve.state(place.clone()).runs.is_empty());
    assert!(improve.planned()[0].last > first);
    mac.home(
        ".claude/projects/demo/22222222-0000.jsonl",
        &row("2090-01-01T08:00:00Z"),
    );
    assert_eq!(
        improve
            .review_planned(snapshot.clone(), improve.planned().remove(0))
            .unwrap(),
        None
    );
    let after = improve.planned()[0].last;
    std::thread::sleep(std::time::Duration::from_millis(5_010));
    mac.home(
        ".claude/projects/demo/33333333-0000.jsonl",
        &row(&utc(after + 1)),
    );
    assert!(matches!(
        improve.review_planned(snapshot.clone(), improve.planned().remove(0)),
        Err(ImproveError::NoProgram)
    ));
    let last = improve.planned()[0].last;
    drop(improve);
    let improve = core.improve().unwrap();
    assert_eq!(improve.planned()[0].last, last);
    assert_eq!(improve.planned()[0].client.as_deref(), Some("second"));
    let failed = improve.state(place.clone()).runs[0].id.clone();
    assert!(matches!(
        improve.retry(snapshot, failed.clone()),
        Err(ImproveError::NoProgram)
    ));
    assert_eq!(improve.state(place.clone()).runs[0].id, failed);
    assert_eq!(improve.planned()[0].last, last);
    assert!(!improve.busy());
    assert!(!improve.state(place.clone()).reviewing);
    assert!(matches!(
        improve.state(place.clone()).runs[0].state,
        RunState::Failed {
            reason: FailureReason::NotFound,
            ..
        }
    ));
    improve.set_schedule(place.clone(), None, None).unwrap();
    assert!(improve.planned().is_empty());
    std::thread::sleep(std::time::Duration::from_millis(3));
    improve.set_schedule(place, Some(schedule), None).unwrap();
    assert!(improve.planned()[0].last > last);
}

#[test]
fn stopping_with_a_window_open_allows_an_immediate_restart() {
    let mac = Mac::new();
    let core = mac.core();
    let first = core.improve().unwrap();
    let window = first.clone();
    let place = ReviewPlace {
        tool: layerglass_core::model::ToolId::Codex,
        setup: "test".into(),
        project: None,
    };
    let plan = Schedule {
        hour: 12,
        weekday: None,
    };
    first.set_schedule(place.clone(), Some(plan), None).unwrap();
    first.stop();
    window.stop();
    assert!(window.planned().is_empty());
    assert!(matches!(
        window.set_schedule(place.clone(), None, None),
        Err(ImproveError::Gone)
    ));
    let lock = std::fs::File::open(mac.data.join("improve.lock")).unwrap();
    lock.try_lock().unwrap();
    drop(lock);
    let next = core.improve().unwrap();
    assert_eq!(next.state(place.clone()).schedule, Some(plan));
    next.set_schedule(place, None, None).unwrap();
}

#[test]
fn opening_improve_creates_its_directory_or_reports_a_save_failure() {
    let mac = Mac::new();
    assert!(!mac.data.exists());
    mac.core().improve().unwrap().stop();
    assert!(mac.data.join("improve.sqlite").is_file());

    let mut blocked = Mac::new();
    std::fs::write(&blocked.data, "not a directory").unwrap();
    blocked.data.push("nested");
    assert!(matches!(
        blocked.core().improve(),
        Err(ImproveError::CantSave { .. })
    ));
}

#[test]
fn database_failures_keep_their_type_for_localization() {
    let mac = Mac::new();
    std::fs::create_dir_all(&mac.data).unwrap();
    std::fs::write(mac.data.join("improve.sqlite"), "corrupt").unwrap();
    assert!(matches!(
        mac.core().improve(),
        Err(ImproveError::DatabaseDamaged)
    ));
}

#[test]
fn review_accepts_the_same_project_aliases_as_the_session_list() {
    for linked in [false, true] {
        let mac = Mac::new();
        mac.home(".claude/settings.json", "{}");
        mac.home("shop/CLAUDE.md", "rule");
        let project = mac.path("shop");
        let alias = mac.path("shortcut");
        std::os::unix::fs::symlink(&project, &alias).unwrap();
        let cwd = if linked { &alias } else { &project };
        let row = serde_json::json!({"type":"user","cwd":cwd,"timestamp":"2026-12-01T08:00:00Z",
            "message":{"role":"user","content":"try again"}});
        mac.home(
            ".claude/projects/shop/11111111-0000.jsonl",
            &format!("{row}\n"),
        );
        let core = mac.core();
        let snapshot = core.scan().unwrap();
        let place = ReviewPlace {
            tool: snapshot.report().tools[0].id,
            setup: snapshot.report().tools[0].setups[0].id.clone(),
            project: Some(layerglass_core::project_id(&project)),
        };
        let found = snapshot
            .sessions(
                place.setup.clone(),
                place.project.clone(),
                layerglass_app::SessionReading::new(),
            )
            .unwrap();
        assert_eq!(found.rows().len(), 1);
        let id = found.rows()[0].id.clone();
        let result = core
            .improve()
            .unwrap()
            .review(snapshot, found, place, vec![id]);
        assert!(
            matches!(result, Err(ImproveError::NoProgram)),
            "linked={linked}, {result:?}"
        );
    }
}

#[test]
fn a_changed_plan_has_a_distinct_error_for_the_window() {
    assert!(matches!(
        ImproveError::from(ReviewError::SuggestionChanged),
        ImproveError::SuggestionChanged
    ));
}

#[test]
fn changes_distinguish_an_empty_list_from_a_closed_store() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let roots = layerglass_core::Roots {
        home: root.join("home"),
        system: root.join("system"),
        user_name: None,
        added: vec![],
    };
    let core = Core::with_roots(roots, root.join("data"), Arc::new(LocalVolumes));
    let improve = core.improve().unwrap();
    assert!(improve.changes("demo".into()).unwrap().is_empty());
    improve.stop();
    assert!(matches!(
        improve.changes("demo".into()),
        Err(ImproveError::Gone)
    ));
    assert!(matches!(
        improve.reopen("demo".into()),
        Err(ImproveError::Gone)
    ));
    assert!(matches!(
        improve.undo("demo".into(), Conflicts::Ask),
        Err(ImproveError::Gone)
    ));
}

#[test]
fn unresolved_changes_and_later_edits_have_distinct_messages() {
    use layerglass_review::ReviewError;
    assert!(matches!(
        ImproveError::from(ReviewError::UndoFirst),
        ImproveError::UndoFirst
    ));
    assert!(
        matches!(ImproveError::from(ReviewError::FileChanged{path:"AGENTS.md".into()}),ImproveError::FileChanged{path} if path=="AGENTS.md")
    );
}

#[test]
fn planned_skips_its_own_reviews_and_changes_even_with_followups() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    mac.home("project/CLAUDE.md", "rule");
    let cwd = mac.path("project");
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let place = ReviewPlace {
        tool: snapshot.report().tools[0].id,
        setup: snapshot.report().tools[0].setups[0].id.clone(),
        project: None,
    };
    let improve = core.improve().unwrap();
    improve
        .set_schedule(
            place.clone(),
            Some(Schedule {
                hour: 12,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    let row = |time, content: &str| {
        serde_json::json!({"type":"user","cwd":cwd,"timestamp":utc(time),"message":{"role":"user","content":content}}).to_string()+"\n"
    };
    let after = improve.planned()[0].last;
    let marker = layerglass_core::agents::MARKER;
    for (file, task) in [("11111111", "review"), ("22222222", "change")] {
        mac.home(
            &format!(".claude/projects/demo/{file}-0000.jsonl"),
            &(row(after + 1, &format!("{marker}\n{task}")) + &row(after + 2, "followup")),
        );
    }
    std::thread::sleep(std::time::Duration::from_millis(5_010));
    let sessions = snapshot
        .sessions(
            place.setup.clone(),
            None,
            layerglass_app::SessionReading::new(),
        )
        .unwrap();
    assert!(sessions.rows().is_empty());
    assert_eq!(
        improve
            .review_planned(snapshot.clone(), improve.planned().remove(0))
            .unwrap(),
        None
    );
    assert!(improve.state(place.clone()).runs.is_empty());
    let after = improve.planned()[0].last;
    mac.home(
        ".claude/projects/demo/33333333-0000.jsonl",
        &row(after + 1, &format!("explain {marker}")),
    );
    std::thread::sleep(std::time::Duration::from_millis(5_010));
    assert!(matches!(
        improve.review_planned(snapshot, improve.planned().remove(0)),
        Err(ImproveError::NoProgram)
    ));
}

#[test]
fn a_plan_changed_before_submission_keeps_the_next_attempt() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let tool = &snapshot.report().tools[0];
    let place = ReviewPlace {
        tool: tool.id,
        setup: tool.setups[0].id.clone(),
        project: None,
    };
    let improve = core.improve().unwrap();
    let schedule = Schedule {
        hour: 8,
        weekday: None,
    };
    improve
        .set_schedule(place.clone(), Some(schedule), Some("first".into()))
        .unwrap();
    let old = improve.planned().remove(0);
    improve
        .set_schedule(place.clone(), Some(schedule), Some("second".into()))
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    assert!(
        improve
            .review_planned(snapshot.clone(), old.clone())
            .is_err()
    );
    assert_eq!(improve.planned()[0].last, old.last);
    assert!(improve.state(place.clone()).runs.is_empty());
    let new = improve.planned().remove(0);
    assert_eq!(
        improve
            .review_planned(snapshot.clone(), new.clone())
            .unwrap(),
        None
    );
    assert!(improve.planned()[0].last > old.last);
    assert!(improve.review_planned(snapshot, new).is_err());
}

#[test]
fn a_session_read_failure_survives_automatic_review_and_reopening() {
    let mac = Mac::new();
    mac.home(".config/opencode/opencode.json", "{}");
    mac.home(".local/share/opencode/opencode.db", "invalid database");
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let tool = snapshot
        .report()
        .tools
        .into_iter()
        .find(|t| layerglass_app::tool_name(t.id) == "OpenCode")
        .unwrap();
    let place = ReviewPlace {
        tool: tool.id,
        setup: tool.setups[0].id.clone(),
        project: None,
    };
    let improve = core.improve().unwrap();
    improve
        .set_schedule(
            place.clone(),
            Some(Schedule {
                hour: 8,
                weekday: None,
            }),
            None,
        )
        .unwrap();
    let err = improve
        .review_planned(snapshot.clone(), improve.planned().remove(0))
        .unwrap_err();
    assert!(
        matches!(
            err,
            ImproveError::Session {
                problem: SessionProblem::DatabaseBusy
            }
        ),
        "{err:?}"
    );
    let before = improve.state(place.clone()).runs;
    assert_eq!(
        before[0].state,
        RunState::SessionFailed {
            problem: SessionProblem::DatabaseBusy
        }
    );
    improve.stop();
    let reopened = core.improve().unwrap();
    assert_eq!(reopened.state(place).runs, before);
    let retry = reopened.retry(snapshot, before[0].id.clone()).unwrap_err();
    assert_eq!(retry.to_string(), err.to_string());
}

#[test]
fn manual_review_distinguishes_a_missing_session_from_an_unknown_id() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", "{}");
    let cwd = mac.path("demo");
    mac.home("demo/CLAUDE.md", "rule");
    let row = serde_json::json!({"type":"user","cwd":cwd,"timestamp":"2026-12-01T08:00:00Z",
        "message":{"role":"user","content":"try again"}});
    let path = mac.home(
        ".claude/projects/demo/11111111-0000.jsonl",
        &format!("{row}\n"),
    );
    let core = mac.core();
    let snapshot = core.scan().unwrap();
    let tool = &snapshot.report().tools[0];
    let place = ReviewPlace {
        tool: tool.id,
        setup: tool.setups[0].id.clone(),
        project: None,
    };
    let found = snapshot
        .sessions(
            place.setup.clone(),
            None,
            layerglass_app::SessionReading::new(),
        )
        .unwrap();
    let id = found.rows()[0].id.clone();
    let improve = core.improve().unwrap();
    std::fs::remove_file(path).unwrap();
    let review = |id| improve.review(snapshot.clone(), found.clone(), place.clone(), vec![id]);
    assert!(matches!(
        review(id),
        Err(ImproveError::Session {
            problem: SessionProblem::Gone
        })
    ));
    assert!(matches!(review("unknown".into()), Err(ImproveError::Gone)));
}
