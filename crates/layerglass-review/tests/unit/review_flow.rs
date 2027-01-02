#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::model::ReviewWindow;
use serde_json::json;

#[test]
fn one_machine_review_and_two_project_reviews_both_give_one_global_suggestion() {
    for together in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let mut one = request(home, "first", &["please use pnpm"]);
        let two = request(home, "second", &["use pnpm here too"]);
        let local = one.place.clone();
        let other = two.place.clone();
        let machine = ReviewPlace {
            project: None,
            ..local.clone()
        };
        let sessions = [one.sessions[0].0.id.clone(), two.sessions[0].0.id.clone()];
        let initial = if together {
            one.place = machine.clone();
            one.sessions.extend(two.sessions);
            one.folders.extend(two.folders);
            let reviews = open(
                home,
                Arc::new(|job, _, _| {
                    assert!(
                        job.prompt.contains("please use pnpm")
                            && job.prompt.contains("use pnpm here too")
                    );
                    let mut response = answer();
                    response["suggestions"][0]["reach"] = json!("global");
                    response["suggestions"][0]["evidence"] = json!([1, 2]);
                    Ok(Answer {
                        text: response.to_string(),
                    })
                }),
            );
            reviews.review(one).unwrap();
            wait(|| !reviews.busy());
            reviews.state(&machine).suggestions[0].id.clone()
        } else {
            let reviews = open(home, Arc::new(|_, _, _| ok()));
            reviews.review(one).unwrap();
            wait(|| !reviews.busy());
            let first = reviews.state(&local).suggestions.remove(0);
            assert_eq!(first.recommended, Reach::Project);
            drop(reviews);
            let id = first.id.clone();
            let reviews = open(
                home,
                Arc::new(move |job, _, _| {
                    assert!(job.prompt.contains(&id));
                    let mut response = answer();
                    response["suggestions"][0]["reach"] = json!("global");
                    response["suggestions"][0]["same_as"] = json!(id);
                    response["suggestions"][0]["title"] = json!("same problem, new title");
                    Ok(Answer {
                        text: response.to_string(),
                    })
                }),
            );
            reviews.review(two).unwrap();
            wait(|| !reviews.busy());
            first.id
        };
        let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
        for place in [&local, &other, &machine] {
            let state = reviews.state(place);
            assert_eq!(state.suggestions.len(), 1);
            let suggestion = &state.suggestions[0];
            assert_eq!(suggestion.id, initial);
            assert_eq!(suggestion.recommended, Reach::Global);
            assert_eq!(suggestion.reach, Reach::Global);
            assert_eq!(suggestion.quotes.len(), 2);
        }
        let elsewhere = ReviewPlace {
            setup: "another".into(),
            ..machine.clone()
        };
        for session in sessions {
            let related = |place| {
                reviews
                    .state(place)
                    .suggestions
                    .into_iter()
                    .filter(|s| s.quotes.iter().any(|q| q.session.id == session))
                    .collect::<Vec<_>>()
            };
            let here = related(&machine);
            assert_eq!(here.len(), 1);
            assert_eq!(here[0].id, initial);
            assert!(related(&elsewhere).is_empty());
        }
    }
}

#[test]
fn bogus_evidence_unknown_suggestions_invalid_targets_and_rejected_quotes_stay_out_of_pending() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let first = open(home, Arc::new(|_, _, _| ok()));
    let (place, id) = ready(home, &first);
    first.reject(&id, 0, Reach::Project).unwrap();
    drop(first);
    let rejected = id.clone();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            let row = answer()["suggestions"][0].clone();
            let mut responses = Vec::new();
            for (title, key, value) in [
                ("invented number", "evidence", json!([999])),
                ("unknown prior", "same_as", json!("not-on-the-list")),
                ("already declined", "same_as", json!(rejected)),
                (
                    "outside project",
                    "project_files",
                    json!([{"path":"../forbidden.md","change":"change"}]),
                ),
                (
                    "invalid parent",
                    "project_files",
                    json!([{"path":"file/guide.md","change":"change"}]),
                ),
            ] {
                let mut proposal = row.clone();
                proposal["title"] = json!(title);
                proposal["global_files"] = json!([]);
                proposal[key] = value;
                responses.push(proposal);
            }
            Ok(Answer {
                text: json!({"suggestions":responses}).to_string(),
            })
        }),
    );
    fs::write(home.join("project/file"), "not a directory").unwrap();
    let req = request(home, "project", &["pnpm"]);
    reviews.review(req).unwrap();
    wait(|| !reviews.busy());
    let state = reviews.state(&place);
    assert_eq!(state.suggestions.len(), 1);
    assert_eq!(state.suggestions[0].id, id);
    assert_eq!(state.suggestions[0].status, SuggestionStatus::Rejected);
    assert_eq!(state.runs[0].state, RunState::NothingFound);
}

#[test]
fn progress_shortens_home_inside_commands_without_changing_similar_paths_or_exposing_secrets() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("demo user");
    fs::create_dir(&home).unwrap();
    let reviews = open(&home, Arc::new(|_, _, _| unreachable!()));
    let home = home.display();
    let title = format!("cp '{home}/draft' '{home}-other/file' && cat {home}/rules && cd {home}");
    let shown = |title: &str| {
        let step = Progress {
            kind: StepKind::Command,
            title: title.into(),
            edited: Vec::new(),
        };
        reviews.work.progress("job", &step);
        let step = reviews.work.steps()["job"].clone();
        assert_eq!(step.kind, StepKind::Command);
        step.title
    };
    assert_eq!(
        shown(&title),
        format!("cp '~/draft' '{home}-other/file' && cat ~/rules && cd ~")
    );
    assert_eq!(
        shown(&format!("read {home}/notes API_KEY=synthetic_progress")),
        "read ~/notes API_KEY=••••••••"
    );
}

#[test]
fn progress_and_failure_mask_secrets_before_the_window_reads_them() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let release = Arc::new(AtomicBool::default());
    let done = release.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, progress| {
            assert!(!job.prompt.contains("synthetic_input"));
            progress(Progress {
                kind: StepKind::Command,
                title: "checking API_KEY=synthetic_progress".into(),
                edited: vec![],
            });
            wait(|| done.load(Ordering::SeqCst) || cancel.is_cancelled());
            Err(RunFailure {
                reason: FailureReason::Other,
                detail: "service unavailable API_KEY=synthetic_error".into(),
            })
        }),
    );
    let mut req = request(home, "project", &["API_KEY=synthetic_input"]);
    req.sessions[0].0.title = "example API_KEY=synthetic_title".into();
    let place = req.place.clone();
    reviews.review(req).unwrap();
    wait(
        || matches!(&reviews.state(&place).runs[0].state, RunState::Running {step: Some(step)} if step.title.contains("checking")),
    );
    assert!(!format!("{:?}", reviews.state(&place)).contains("synthetic_"));
    release.store(true, Ordering::SeqCst);
    wait(|| !reviews.busy());
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    let state = reopened.state(&place);
    assert!(
        matches!(&state.runs[0].state, RunState::Failed{reason:FailureReason::Other, detail} if detail.contains("service unavailable"))
    );
    assert!(!format!("{state:?}").contains("synthetic_"));
    drop(reopened);
    let db = fs::read(home.join("app/improve.sqlite")).unwrap();
    assert!(!String::from_utf8_lossy(&db).contains("synthetic_"));
}

#[test]
fn review_matches_the_same_project_aliases_as_the_session_list() {
    let _scope = scope();
    for linked in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let home = &dir.path().canonicalize().unwrap();
        let project = home.join("shop");
        let alias = home.join("shortcut");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("CLAUDE.md"), "rule").unwrap();
        std::os::unix::fs::symlink(&project, &alias).unwrap();
        let cwd = if linked { &alias } else { &project };
        let row = serde_json::json!({"type":"user","cwd":cwd,"timestamp":"2026-12-01T08:00:00Z",
            "message":{"role":"user","content":"try again"}});
        let claude = home.join(".claude");
        fs::create_dir_all(claude.join("projects/shop")).unwrap();
        fs::write(claude.join("settings.json"), "{}").unwrap();
        fs::write(
            claude.join("projects/shop/11111111-0000.jsonl"),
            format!("{row}\n"),
        )
        .unwrap();
        let scan = layerglass_core::scan(&reading(home).roots);
        let tool = scan
            .report()
            .tools
            .iter()
            .find(|t| t.id == layerglass_core::model::ToolId::ClaudeCode)
            .unwrap();
        let expected = layerglass_core::project_id(&project);
        let (list, rows) = scan
            .sessions(
                &tool.setups[0].id,
                Some(&expected),
                Arc::new(JsonLines),
                &|| false,
            )
            .unwrap();
        assert_eq!(rows.len(), 1, "linked={linked}");
        let mut session = list.open(&rows[0].id).unwrap();
        session.read(&|| false).unwrap();
        assert!(Request::has_input(&session, None));
        assert_eq!(
            session.matching_project(|id| id == expected),
            Some(expected)
        );
        assert_eq!(
            session.matching_project(|_| true),
            Some(layerglass_core::project_id(cwd))
        );
    }
}

#[test]
fn a_new_review_replaces_the_messages_left_by_earlier_reviews_of_the_same_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let offline = Arc::new(AtomicBool::new(true));
    let fails = offline.clone();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            if fails.load(Ordering::SeqCst) {
                Err(RunFailure {
                    reason: FailureReason::Offline,
                    detail: String::new(),
                })
            } else {
                Ok(Answer {
                    text: json!({"suggestions": []}).to_string(),
                })
            }
        }),
    );
    let place = ReviewPlace {
        project: None,
        ..request(home, "first", &["pnpm"]).place
    };
    let review = |name: &str| {
        let mut req = request(home, name, &["pnpm"]);
        req.place = place.clone();
        reviews.review(req).unwrap();
        wait(|| !reviews.busy());
        let left = reviews.state(&place).runs.into_iter();
        left.map(|run| {
            let failed = matches!(run.state, RunState::Failed { .. });
            (run.sessions[0].id.clone(), failed)
        })
        .collect::<Vec<_>>()
    };
    let first = review("first")[0].0.clone();
    assert_eq!(review("first"), [(first.clone(), true)]);
    let second = review("second")[0].0.clone();
    offline.store(false, Ordering::SeqCst);
    assert_eq!(
        review("first"),
        [(first.clone(), false), (second.clone(), true)]
    );
    assert_eq!(
        review("first"),
        [(first.clone(), false), (second.clone(), true)]
    );
    assert_eq!(review("second"), [(second, false), (first, false)]);
}

#[path = "review_coverage.rs"]
mod review_coverage;

#[test]
fn latest_success_follows_completion_in_its_own_place_even_after_reopening() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let step = AtomicUsize::new(0);
    let reviews = open(
        home,
        Arc::new(move |_, _, _| match step.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => ok(),
            2 => Ok(Answer {
                text: json!({"suggestions": []}).to_string(),
            }),
            _ => Err(RunFailure {
                reason: FailureReason::Offline,
                detail: String::new(),
            }),
        }),
    );
    let place = request(home, "project", &["first"]).place;
    let machine = ReviewPlace {
        project: None,
        ..place.clone()
    };
    let run = |words: &str| {
        let id = reviews.review(request(home, "project", &[words])).unwrap();
        wait(|| !reviews.busy());
        id
    };
    assert_eq!(reviews.state(&place).latest, None);
    let first = run("first");
    let suggestion = reviews.state(&place).suggestions[0].id.clone();
    assert_eq!(
        reviews.state(&place).latest,
        Some(crate::model::LatestReview {
            id: first,
            added: vec![suggestion.clone()],
            updated: Vec::new(),
        })
    );
    let next = run("second");
    assert_eq!(
        reviews.state(&place).latest,
        Some(crate::model::LatestReview {
            id: next,
            added: Vec::new(),
            updated: vec![suggestion],
        })
    );
    let empty = run("third");
    assert!(!reviews.dismiss(&empty));
    run("offline");
    reviews
        .work
        .store
        .write(|book, _| {
            Arc::make_mut(book.runs.get_mut(&empty).unwrap())
                .run
                .started = 0;
            Ok(())
        })
        .unwrap();
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| unreachable!()));
    assert_eq!(
        reopened.state(&place).latest,
        Some(crate::model::LatestReview {
            id: empty,
            added: Vec::new(),
            updated: Vec::new(),
        })
    );
    assert_eq!(reopened.state(&machine).latest, None);
}

#[test]
fn a_suggestion_counts_as_added_when_it_first_becomes_visible() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let run = |words: &str| {
        let req = request(home, "project", &[words]);
        let place = req.place.clone();
        reviews.review(req).unwrap();
        wait(|| !reviews.busy());
        reviews.state(&place).latest.unwrap()
    };
    let id = run("first").added.remove(0);
    reviews
        .work
        .store
        .write(|book, _| {
            Arc::make_mut(book.entries.get_mut(&id).unwrap()).visible = false;
            Ok(())
        })
        .unwrap();
    assert_eq!(run("second").added, std::slice::from_ref(&id));
    let again = run("third");
    assert_eq!(
        (again.updated, again.added),
        (vec![id], Vec::<String>::new())
    );
}

#[test]
fn old_successes_without_completion_order_use_start_time_then_id() {
    let sample: serde_json::Value = serde_json::from_str(include_str!("fixtures/v2.json")).unwrap();
    let row: crate::store::History = serde_json::from_value(sample["review"].clone()).unwrap();
    let mut book = crate::store::Book::default();
    for (id, started) in [("a", 3), ("z", 2), ("b", 3)] {
        let mut old = row.clone();
        old.run.id = id.into();
        old.run.started = started;
        book.runs.insert(id.into(), Arc::new(old));
    }
    assert_eq!(book.latest_review(&row.run.place).unwrap().run.id, "b");
}

#[test]
fn successful_reviews_count_with_or_without_suggestions_but_only_empty_results_show_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let count = AtomicUsize::new(0);
    let reviews = open(
        dir.path(),
        Arc::new(move |_, _, _| {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                ok()
            } else {
                Ok(Answer {
                    text: json!({"suggestions":[]}).to_string(),
                })
            }
        }),
    );
    for empty in [false, true] {
        let req = request(dir.path(), "project", &["pnpm"]);
        let place = req.place.clone();
        let id = reviews.review(req).unwrap();
        wait(|| !reviews.busy());
        let state = reviews.state(&place);
        let latest = state.latest.unwrap();
        assert_eq!(latest.id, id);
        assert_eq!(latest.added.is_empty(), empty);
        assert!(!state.reviewed.is_empty());
        assert_eq!(state.runs.len(), usize::from(empty));
        if empty {
            assert_eq!(state.runs[0].id, id);
            assert_eq!(state.runs[0].state, RunState::NothingFound);
        }
    }
}
