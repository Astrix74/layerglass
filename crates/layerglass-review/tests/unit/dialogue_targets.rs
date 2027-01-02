use super::*;

fn redirect(id: &str) -> Value {
    json!({"reply":"I will check that scope","suggestion":null,"switch_to":id})
}

fn automatic(home: &Path, shown: Suggestion, source: Reach) -> DialogueRequest {
    let mut input = adjustment(home, shown, (source == Reach::Project).then_some("project"));
    input.source = source;
    input.scope = None;
    input.message = "Only use this in second".into();
    input
}

#[test]
fn words_can_narrow_global_or_change_projects_using_only_the_new_targets_rules() {
    for source in [Reach::Global, Reach::Project] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let second = layerglass_core::project_id(&home.join("second"));
        let wanted = second.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let started = calls.clone();
        let reviews = open(
            home,
            Arc::new(move |job, _, _| {
                if job.schema == Some(crate::material::SCHEMA) {
                    return ok();
                }
                assert_eq!(job.task.kind, TaskKind::Review);
                assert!(job.prompt.contains("Only use this in second"));
                match started.fetch_add(1, Ordering::SeqCst) {
                    0 => {
                        assert!(job.prompt.contains(&wanted));
                        assert!(job.prompt.contains(r#""name":"second""#));
                        assert!(job.prompt.contains(r#""allow_global":true"#));
                        assert!(job.schema.unwrap().contains("switch_to"));
                        assert!(!job.prompt.contains("rules for second"));
                        result(redirect(&wanted))
                    }
                    1 => {
                        assert!(job.task.folder.ends_with("second"));
                        assert!(job.agent.program.ends_with("second-tool"));
                        assert!(job.prompt.contains("rules for second"));
                        assert!(job.prompt.contains("quote from second"));
                        assert!(!job.prompt.contains("quote from first"));
                        assert!(!job.prompt.contains("allow_global"));
                        assert!(!job.schema.unwrap().contains("switch_to"));
                        result(adjusted())
                    }
                    _ => unreachable!(),
                }
            }),
        );
        let req = request(home, "project", &["quote from first"]);
        let place = req.place.clone();
        reviews.review(req).unwrap();
        wait(|| !reviews.busy());
        reviews
            .review(request(home, "second", &["quote from second"]))
            .unwrap();
        wait(|| !reviews.busy());
        let shown = reviews.state(&place).suggestions.remove(0);
        let after = send(&reviews, automatic(home, shown, source)).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(after.turns.len(), 1);
        assert_eq!(
            after.turns[0].scope,
            Some(DraftScope::Project { id: second.clone() })
        );
        assert!(matches!(
            after.turns[0].status,
            TurnStatus::Answered { draft: Some(2), .. }
        ));
        assert_eq!(after.project.unwrap().id, second);
        assert!(after.global_files.is_empty());
    }
}

#[test]
fn invalid_invented_repeated_and_menu_overriding_targets_keep_the_draft() {
    for mode in ["invented", "global", "second-hop", "menu", "mixed", "same"] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let project = layerglass_core::project_id(&home.join("project"));
        let calls = Arc::new(AtomicUsize::new(0));
        let started = calls.clone();
        let reviews = open(
            home,
            Arc::new(move |job, _, _| {
                if job.schema == Some(crate::material::SCHEMA) {
                    let mut data = answer();
                    if mode == "global" {
                        data["suggestions"][0]["global_files"] = json!([]);
                    }
                    return result(data);
                }
                let n = started.fetch_add(1, Ordering::SeqCst);
                if mode == "menu" || n > 0 {
                    assert!(!job.prompt.contains("allow_global"));
                }
                if mode == "global" {
                    assert!(job.prompt.contains(r#""allow_global":false"#));
                }
                let mut response = redirect(match mode {
                    "invented" => "fictional",
                    "same" => &project,
                    "second-hop" if n > 0 => &project,
                    _ => "global",
                });
                if mode == "mixed" {
                    response["suggestion"] = adjusted()["suggestion"].take();
                }
                result(response)
            }),
        );
        let (_, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        let shown = reviews.suggestion(&id).unwrap();
        let mut req = automatic(home, shown.clone(), Reach::Project);
        if mode == "menu" {
            req.scope = Some(DraftScope::Project {
                id: shown.project.as_ref().unwrap().id.clone(),
            });
        }
        let after = send(&reviews, req).unwrap();
        assert!(
            matches!(after.turns[0].status, TurnStatus::Failed { .. }),
            "{mode}"
        );
        assert_eq!(after.drafts, shown.drafts);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            if mode == "second-hop" { 2 } else { 1 },
            "{mode}"
        );
    }
}

#[test]
fn cancellation_during_second_run_discards_even_a_complete_reply() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let project = layerglass_core::project_id(&home.join("project"));
    let wanted = project.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let started = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |job, cancel, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            if started.fetch_add(1, Ordering::SeqCst) == 0 {
                return result(redirect(&wanted));
            }
            wait(|| cancel.is_cancelled());
            result(adjusted())
        }),
    );
    let (place, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let first = reviews.suggestion(&id).unwrap();
    let number = reviews
        .send_message(automatic(home, first.clone(), Reach::Global))
        .unwrap();
    wait(|| !reviews.busy() || calls.load(Ordering::SeqCst) == 2);
    let running = reviews.state(&place).suggestions.remove(0);
    assert_eq!(
        running.turns[0].scope,
        Some(DraftScope::Project { id: project })
    );
    let waiting = {
        let mut jobs = reviews.work.active();
        jobs.queue("change", first.tool, home.join("project"));
        let waiting = jobs.waiting("change");
        jobs.remove("change");
        waiting
    };
    assert!(reviews.cancel_message(&id, number));
    assert!(
        waiting,
        "accepting a suggestion in the same directory must wait for the discussion to finish after the scope changes"
    );
    wait(|| !reviews.busy());
    let after = reviews.suggestion(&id).unwrap();
    assert_eq!(after.drafts, first.drafts);
    assert!(matches!(
        after.turns[0].status,
        TurnStatus::Failed {
            reason: FailureReason::Cancelled,
            ..
        }
    ));
}

#[test]
fn a_question_without_a_scope_change_uses_one_call_and_the_current_plan() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let calls = Arc::new(AtomicUsize::new(0));
    let started = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            started.fetch_add(1, Ordering::SeqCst);
            assert!(job.task.folder.ends_with("project"));
            assert!(job.prompt.contains("use pnpm"));
            assert!(!job.prompt.contains("always use pnpm"));
            result(json!({"reply":"because","suggestion":null,"switch_to":null}))
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    let mut req = automatic(home, shown.clone(), Reach::Project);
    req.message = "Why?".into();
    let after = send(&reviews, req).unwrap();
    assert_eq!(after.drafts, shown.drafts);
    assert_eq!(after.turns[0].scope, None);
    assert_eq!(
        after.turns[0].status,
        TurnStatus::Answered {
            reply: "because".into(),
            draft: None
        }
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_project_must_still_match_the_snapshot_when_the_agent_requests_it() {
    for hidden in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let project = layerglass_core::project_id(&home.join("project"));
        let wanted = project.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let started = calls.clone();
        let reviews = open(
            home,
            Arc::new(move |job, _, _| {
                if job.schema == Some(crate::material::SCHEMA) {
                    return ok();
                }
                started.fetch_add(1, Ordering::SeqCst);
                assert_eq!(job.prompt.contains(&wanted), !hidden);
                result(redirect(&wanted))
            }),
        );
        let (_, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        let first = reviews.suggestion(&id).unwrap();
        let mut req = automatic(home, first.clone(), Reach::Global);
        let other = home.join("unrelated");
        fs::create_dir_all(&other).unwrap();
        if hidden {
            req.projects.insert(project, other);
        } else {
            let resolve = req.resolve.clone();
            req.resolve = Arc::new(move |id| {
                let mut target = resolve(id)?;
                target.folder = other.clone();
                Ok(target)
            });
        }
        let after = send(&reviews, req).unwrap();
        assert!(matches!(after.turns[0].status, TurnStatus::Failed { .. }));
        assert_eq!(after.drafts, first.drafts);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_global_target_uses_the_tools_own_configuration_and_keeps_one_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            if job.task.folder.ends_with("project") {
                return result(redirect("global"));
            }
            assert_eq!(job.task.folder, job.agent.home);
            assert!(job.prompt.contains("rules for .codex"));
            let mut row = answer()["suggestions"][0].take();
            row["reach"] = json!("global");
            row["project_files"] = json!([]);
            result(json!({"reply":"global draft","suggestion":row}))
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let mut req = automatic(home, reviews.suggestion(&id).unwrap(), Reach::Project);
    req.message = "Use this in all projects".into();
    let after = send(&reviews, req).unwrap();
    assert_eq!(after.reach, Reach::Global);
    assert_eq!(after.turns.len(), 1);
    assert_eq!(after.turns[0].scope, Some(DraftScope::Global));
    assert_eq!(after.drafts.len(), 2);
}

#[test]
fn redirect_waits_for_an_active_change_and_releases_the_previous_folder() {
    let mut jobs = crate::reviews::background::Jobs::default();
    let tool = layerglass_core::model::ToolId::Codex;
    jobs.queue("dialogue", tool, "first".into());
    jobs.begin("dialogue");
    jobs.queue("change", tool, "second".into());
    jobs.begin("change");
    jobs.queue("next", tool, "first".into());
    assert!(jobs.waiting("next"));
    jobs.redirect("dialogue", "second".into());
    assert!(!jobs.waiting("next"));
    assert!(jobs.waiting("dialogue"));
    jobs.remove("change");
    assert!(!jobs.waiting("dialogue"));
}

#[test]
fn redirected_turn_reports_the_target_while_waiting_and_can_be_cancelled() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let project = layerglass_core::project_id(&home.join("project"));
    let wanted = project.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            assert_eq!(job.task.folder, job.agent.home);
            result(redirect(&wanted))
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    {
        let mut jobs = reviews.work.active();
        jobs.queue(
            "change",
            layerglass_core::model::ToolId::ClaudeCode,
            home.join("project"),
        );
        jobs.begin("change");
    }
    let first = reviews.suggestion(&id).unwrap();
    let turn = reviews
        .send_message(automatic(home, first, Reach::Global))
        .unwrap();
    wait(|| reviews.work.active().waiting(&format!("dialogue-{id}")));
    let queued = reviews.suggestion(&id).unwrap().turns.remove(0);
    assert!(reviews.cancel_message(&id, turn));
    reviews.work.active().remove("change");
    wait(|| !reviews.busy());
    assert_eq!(queued.scope, Some(DraftScope::Project { id: project }));
    assert_eq!(queued.status, TurnStatus::Queued);
    assert!(matches!(
        reviews.suggestion(&id).unwrap().turns[0].status,
        TurnStatus::Failed {
            reason: FailureReason::Cancelled,
            ..
        }
    ));
}
