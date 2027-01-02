use super::*;
use crate::model::{DraftAuthor, DraftScope, TurnStatus};
use layerglass_core::agents::Known;
use serde_json::{Value, json};

fn adjustment(home: &Path, shown: Suggestion, name: Option<&str>) -> DialogueRequest {
    let agent = agent(home);
    let folder = name.map_or_else(|| agent.home.clone(), |name| home.join(name));
    let project = name.map(|_| layerglass_core::project_id(&folder));
    let projects: std::collections::BTreeMap<_, _> = shown
        .quotes
        .iter()
        .filter_map(|q| {
            let p = q.session.project.as_ref()?;
            Some((p.id.clone(), home.join(&p.name)))
        })
        .collect();
    let root = home.to_owned();
    let folders = projects.clone();
    DialogueRequest {
        projects,
        resolve: Arc::new(move |id| {
            let mut tool = crate::fixture::agent(&root);
            let folder = id.map_or_else(|| tool.home.clone(), |id| folders[id].clone());
            let name = folder.file_name().unwrap().to_string_lossy();
            tool.program = root.join(format!("{name}-tool"));
            let rule = layerglass_core::agents::KnownRule {
                path: folder.join("AGENTS.md"),
                shown: "AGENTS.md".into(),
                projects: id.map(str::to_owned).into_iter().collect(),
                loads: Some(true),
                note: None,
                text: format!("rules for {name}"),
            };
            Ok(crate::DialogueTarget {
                agent: tool,
                folder,
                known: Known {
                    rules: vec![rule],
                    ..Known::default()
                },
            })
        }),
        agent,
        folder,
        scope: Some(project.map_or(DraftScope::Global, |id| DraftScope::Project { id })),
        source: shown.reach,
        shown,
        message: "avoid changing global settings. API_KEY=synthetic_password".into(),
        known: Known::default(),
        active: Arc::new(|| true),
    }
}

#[test]
fn dialogue_uses_the_plan_selected_on_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    let mut request = adjustment(home, shown, None);
    request.source = Reach::Global;
    let (prompt, _) = crate::material::dialogue(
        &request,
        crate::material::dialogue_schema(request.scope.is_some()).unwrap(),
    )
    .unwrap();
    assert!(prompt.contains("always use pnpm"));
    assert!(!prompt.contains(r#""path":"AGENTS.md""#));
}

fn adjusted() -> Value {
    let mut row = answer()["suggestions"][0].take();
    row["global_files"] = json!([]);
    row["project_files"][0]["change"] = json!("pin manager in project");
    json!({"reply":"Changed wording", "suggestion":row})
}

fn result(value: Value) -> Result<Answer, RunFailure> {
    Ok(Answer {
        text: value.to_string(),
    })
}

#[path = "dialogue_scope.rs"]
mod scope_checks;

#[test]
fn message_old_plan_rules_and_evidence_are_masked_again_before_dialogue() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let mut old = reviews.suggestion(&id).unwrap();
    old.title = "API_KEY=synthetic_title".into();
    old.why = "API_KEY=synthetic_reason".into();
    old.unverified = Some("API_KEY=synthetic_unknown".into());
    old.project_files[0].change = "API_KEY=synthetic_plan".into();
    old.quotes[0].text = "API_KEY=synthetic_evidence".into();
    let mut request = adjustment(home, old, Some("project"));
    request
        .known
        .rules
        .push(layerglass_core::agents::KnownRule {
            path: home.join("project/AGENTS.md"),
            shown: "AGENTS.md".into(),
            loads: Some(true),
            projects: Vec::new(),
            note: Some("API_KEY=synthetic_note".into()),
            text: "API_KEY=synthetic_body".into(),
        });
    let (prompt, evidence) = crate::material::dialogue(
        &request,
        crate::material::dialogue_schema(request.scope.is_some()).unwrap(),
    )
    .unwrap();
    assert_eq!(evidence, 1);
    assert!(prompt.contains("avoid changing global settings"));
    assert!(!prompt.contains("synthetic_"));
}

#[test]
fn invalid_dialogue_requests_do_not_start_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let calls = Arc::new(AtomicUsize::default());
    let started = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            started.fetch_add(1, Ordering::SeqCst);
            ok()
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    let edit = || adjustment(home, shown.clone(), Some("project"));
    for n in 0..7 {
        let mut input = edit();
        match n {
            0 => {
                input.scope = Some(DraftScope::Project {
                    id: "unrelated".into(),
                })
            }
            1 => input.folder = home.to_owned(),
            2 => input.message = " ".into(),
            3 => input.message = "x".repeat(4001),
            4 => input.agent.home = home.to_owned(),
            5 => input.active = Arc::new(|| false),
            _ => input.shown.quotes[0].text = "invented".into(),
        }
        assert!(reviews.send_message(input).is_err());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(reviews.suggestion(&id).unwrap(), shown);
}

#[test]
fn a_failed_or_out_of_scope_reply_keeps_the_complete_draft() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let calls = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            let mut value = adjusted();
            let item = &mut value["suggestion"];
            match calls.fetch_add(1, Ordering::SeqCst) {
                0 => return ok(),
                1 => return result(json!({"suggestions":[]})),
                2 => item["reach"] = json!("global"),
                3 => item["evidence"] = json!([1, 99]),
                4 => item["project_files"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"path":"../AGENTS.md","change":"also edit"})),
                5 => item["same_as"] = json!("other"),
                6 => item["project_files"][0]["path"] = json!("~/.codex/AGENTS.md"),
                7 => *item = answer()["suggestions"][0].take(),
                8 => value["reply"] = json!(" "),
                9 => item["project_files"][0]["path"] = json!("alias"),
                _ => {
                    return Err(RunFailure {
                        reason: FailureReason::SignedOut,
                        detail: "API_KEY=synthetic_password".into(),
                    });
                }
            }
            result(value)
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    std::os::unix::fs::symlink(home.join(".codex/AGENTS.md"), home.join("project/alias")).unwrap();
    let shown = reviews.suggestion(&id).unwrap();
    for n in 1..=10 {
        let after = send(&reviews, adjustment(home, shown.clone(), Some("project"))).unwrap();
        let TurnStatus::Failed { reason, detail } = &after.turns.last().unwrap().status else {
            panic!("{n}")
        };
        assert!(!detail.contains("synthetic_password"));
        assert_eq!(
            *reason,
            if n == 10 {
                FailureReason::SignedOut
            } else {
                FailureReason::Unreadable
            }
        );
        assert_eq!(after.drafts, shown.drafts);
    }
}

fn send(reviews: &Reviews, request: DialogueRequest) -> Result<Suggestion, ReviewError> {
    let id = request.shown.id.clone();
    reviews.send_message(request)?;
    wait(|| !reviews.busy());
    Ok(reviews.suggestion(&id).unwrap())
}

#[test]
fn a_late_reply_cannot_overrule_cancellation_or_revoked_access() {
    for revoke in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let barrier = Arc::new(Barrier::new(2));
        let gate = barrier.clone();
        let reviews = open(
            home,
            Arc::new(move |job, _, progress| {
                if job.schema == Some(crate::material::SCHEMA) {
                    return ok();
                }
                progress(Progress {
                    kind: StepKind::Edit,
                    title: "API_KEY=synthetic_password".into(),
                    edited: vec![],
                });
                gate.wait();
                gate.wait();
                result(adjusted())
            }),
        );
        let (place, id) = ready(home, &reviews);
        wait(|| !reviews.busy());
        let shown = reviews.suggestion(&id).unwrap();
        let request = || adjustment(home, shown.clone(), Some("project"));
        let active = Arc::new(AtomicBool::new(true));
        let permitted = active.clone();
        let mut r = request();
        r.active = Arc::new(move || permitted.load(Ordering::SeqCst));
        let turn = reviews.send_message(r).unwrap();
        barrier.wait();
        let state = reviews.state(&place);
        assert!(state.reviewing);
        assert!(matches!(
            state.suggestions[0].turns[0].status,
            TurnStatus::Running { step: Some(_) }
        ));
        assert!(!format!("{state:?}").contains("synthetic_password"));
        assert!(matches!(
            reviews.send_message(request()),
            Err(ReviewError::Busy)
        ));
        assert!(matches!(
            reviews.accept_current(choice(home, &id)),
            Err(ReviewError::Busy)
        ));
        assert!(matches!(
            reviews.reject(&id, shown.revision, Reach::Project),
            Err(ReviewError::Busy)
        ));
        if revoke {
            active.store(false, Ordering::SeqCst)
        } else {
            assert!(reviews.cancel_message(&id, turn));
        }
        barrier.wait();
        wait(|| !reviews.busy());
        let current = reviews.suggestion(&id).unwrap();
        assert_eq!(current.drafts, shown.drafts);
        assert!(matches!(current.turns[0].status, TurnStatus::Failed { .. }));
        assert!(!reviews.cancel_message(&id, turn));
    }
}

#[test]
fn a_new_global_draft_is_read_only_and_persists_with_masked_text() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            assert_eq!(job.task.folder, job.agent.home);
            let mut value = answer();
            let row = &mut value["suggestions"][0];
            row["reach"] = json!("global");
            row["global_files"][0]["change"] = json!("API_KEY=synthetic_password");
            row["project_files"] = json!([]);
            result(json!({"reply":"API_KEY=synthetic_response","suggestion":row}))
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let previous = reviews.suggestion(&id).unwrap();
    let updated = send(&reviews, adjustment(home, previous, None)).unwrap();
    assert_eq!(updated.reach, Reach::Global);
    assert!(updated.project_files.is_empty());
    assert_eq!(updated.global_files.len(), 1);
    assert!(
        !updated.global_files[0]
            .change
            .contains("synthetic_password")
    );
    assert!(!home.join(".codex/AGENTS.md").exists());
    drop(reviews);
    let reopened = open(home, Arc::new(|_, _, _| ok()));
    assert_eq!(reopened.suggestion(&id).unwrap(), updated);
    let record = serde_json::to_string(reopened.work.store.read().entries[&id].as_ref()).unwrap();
    assert!(record.contains("avoid changing global settings"));
    assert!(!record.contains("synthetic_"));
    assert_eq!(updated.drafts[1].author, DraftAuthor::Tool);
    reopened
        .reject(&id, updated.revision, Reach::Project)
        .unwrap();
    assert_eq!(
        reopened.suggestion(&id).unwrap().status,
        SuggestionStatus::Rejected
    );
}

#[path = "drafts.rs"]
mod drafts;

#[path = "dialogue_recovery.rs"]
mod recovery;

#[path = "dialogue_targets.rs"]
mod targets;
