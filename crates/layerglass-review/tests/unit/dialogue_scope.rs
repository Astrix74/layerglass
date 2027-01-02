use super::*;

#[test]
fn a_second_projects_alias_keeps_its_original_target_across_merge_reopen_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let (_, first) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let alias = home.join("alias");
    let actual = home.join("second");
    let mut second = request(home, "second", &["also use pnpm"]);
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    // The snapshot derives the ID from the symbolic link's path, but the directory passed to the
    // review already resolves to the actual location.
    let id = layerglass_core::project_id(&alias);
    second.place.project = Some(id.clone());
    second.sessions[0].0.project.as_mut().unwrap().id = id.clone();
    second.folders = [(id.clone(), alias.canonicalize().unwrap())].into();
    reviews.review(second).unwrap();
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&first).unwrap();
    assert_eq!(shown.quotes.len(), 2);
    assert_ne!(shown.project.as_ref().unwrap().id, id);
    reviews
        .reject(&first, shown.revision, Reach::Project)
        .unwrap();
    reviews
        .review(request(home, "third", &["try pnpm again"]))
        .unwrap();
    wait(|| !reviews.busy());
    let merged = reviews.reopen(&first).unwrap();
    assert_ne!(merged, first);
    // The same ID later points to a different directory. A later review can't change the directory
    // associated with the old suggestion or attach messages from the new directory to it.
    fs::rename(&alias, home.join("before")).unwrap();
    std::os::unix::fs::symlink(home.join("third"), &alias).unwrap();
    let mut different = request(home, "third", &["unrelated"]);
    different.place.project = Some(id.clone());
    different.sessions[0].0.project.as_mut().unwrap().id = id.clone();
    different.folders = [(id.clone(), alias.canonicalize().unwrap())].into();
    reviews.review(different).unwrap();
    wait(|| !reviews.busy());
    drop(reviews);

    let calls = Arc::new(AtomicUsize::default());
    let started = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            started.fetch_add(1, Ordering::SeqCst);
            assert!(job.task.folder.ends_with("second"));
            result(adjusted())
        }),
    );
    let shown = reviews.suggestion(&merged).unwrap();
    assert_eq!(shown.quotes.len(), 3);
    let edit = || {
        let mut request = adjustment(home, shown.clone(), Some("alias"));
        request.folder = alias.canonicalize().unwrap();
        send(&reviews, request)
    };
    assert!(matches!(edit(), Err(ReviewError::Unknown)));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    fs::rename(home.join("before"), &alias).unwrap();
    let narrowed = edit().unwrap();
    assert_eq!(narrowed.project.unwrap().id, id);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn changing_scope_alone_replans_but_cannot_follow_a_retargeted_registered_link() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let calls = Arc::new(AtomicUsize::default());
    let started = calls.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            started.fetch_add(1, Ordering::SeqCst);
            if job.schema != Some(crate::material::SCHEMA) {
                result(adjusted())
            } else {
                let mut proposal = answer();
                proposal["suggestions"][0]["project_files"] = json!([]);
                result(proposal)
            }
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    assert_eq!(shown.reach, Reach::Global);
    let mut request = adjustment(home, shown, Some("project"));
    request.message.clear();
    let revised = send(&reviews, request).unwrap();
    assert_eq!(revised.reach, Reach::Project);
    let personal = home.join(".codex/AGENTS.md");
    let project = home.join("project/AGENTS.md");
    fs::write(&personal, "personal").unwrap();
    std::os::unix::fs::symlink(&personal, &project).unwrap();
    let mut accept = choice(home, &id);
    accept.own_files.push(project);
    reviews.accept(accept, &revised).unwrap();
    wait(|| !reviews.busy());
    assert!(matches!(
        reviews.suggestion(&id).unwrap().status,
        SuggestionStatus::Failed { .. }
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(fs::read_to_string(personal).unwrap(), "personal");
}

#[test]
fn selecting_global_does_not_authorize_a_link_into_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                return ok();
            }
            let mut row = answer();
            row["suggestions"][0]["reach"] = json!("global");
            row["suggestions"][0]["project_files"] = json!([]);
            result(json!({"reply":"test","suggestion":row["suggestions"][0]}))
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let shown = reviews.suggestion(&id).unwrap();
    std::os::unix::fs::symlink(
        home.join("project/AGENTS.md"),
        home.join(".codex/AGENTS.md"),
    )
    .unwrap();

    let after = send(&reviews, adjustment(home, shown.clone(), None)).unwrap();
    assert!(matches!(
        after.turns[0].status,
        TurnStatus::Failed {
            reason: FailureReason::Unreadable,
            ..
        }
    ));
    assert_eq!(after.drafts, shown.drafts);
}

#[test]
fn a_global_plan_can_be_rewritten_for_the_second_project_before_acceptance_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let home = root.as_path();
    let revisions = AtomicUsize::new(0);
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            assert!(!job.prompt.contains("synthetic_password"));
            if job.task.kind == TaskKind::Change {
                assert!(job.task.folder.ends_with("second"));
                assert!(job.prompt.contains("use the workspace manager"));
                assert!(!job.prompt.contains("always use pnpm"));
                fs::write(job.task.folder.join("AGENTS.md"), "updated").unwrap();
                return ok();
            }
            if job.schema == Some(crate::material::SCHEMA) {
                if job.prompt.contains("unrelated fresh evidence") {
                    assert!(!job.prompt.contains("wrong package manager"));
                }
                let mut initial = answer();
                initial["suggestions"][0]["project_files"] = json!([]);
                return result(initial);
            }
            assert_eq!(job.task.kind, TaskKind::Review);
            assert!(job.schema.is_some());
            assert!(job.task.also.is_empty());
            assert!(job.task.folder.ends_with("second"));
            assert!(!job.prompt.contains("first project quote"));
            assert!(job.prompt.contains("second project quote"));
            assert!(job.prompt.contains("avoid changing global settings"));
            let mut updated = adjusted();
            if revisions.fetch_add(1, Ordering::SeqCst) > 0 {
                assert!(job.prompt.contains("pin manager in project"));
                updated["suggestion"]["project_files"][0]["change"] =
                    json!("use the workspace manager");
            }
            result(updated)
        }),
    );
    let first = request(home, "project", &["first project quote"]);
    let place = first.place.clone();
    let session = first.sessions[0].0.id.clone();
    reviews.review(first).unwrap();
    wait(|| !reviews.busy());
    reviews
        .review(request(home, "second", &["second project quote"]))
        .unwrap();
    wait(|| !reviews.busy());
    let original = reviews
        .state(&place)
        .suggestions
        .into_iter()
        .find(|s| s.quotes.iter().any(|q| q.session.id == session))
        .unwrap();
    assert_eq!(original.quotes.len(), 2);
    assert_eq!(original.reach, Reach::Global);
    assert!(original.project_files.is_empty());
    let proposed = send(&reviews, adjustment(home, original.clone(), Some("second"))).unwrap();
    assert_eq!(proposed.id, original.id);
    assert_eq!(proposed.quotes, original.quotes);
    assert_eq!(proposed.project.as_ref().unwrap().name, "second");
    assert_eq!(proposed.reach, Reach::Project);
    assert!(proposed.global_files.is_empty());

    assert!(matches!(
        send(&reviews, adjustment(home, original, Some("second"))),
        Err(ReviewError::SuggestionChanged)
    ));
    let revised = send(&reviews, adjustment(home, proposed.clone(), Some("second"))).unwrap();
    assert!(revised.revision > proposed.revision);
    assert!(!home.join("second/AGENTS.md").exists());
    assert!(reviews.changes(&revised.id).unwrap().is_empty());
    reviews
        .review(request(home, "second", &["new evidence"]))
        .unwrap();
    wait(|| !reviews.busy());
    let current = reviews.suggestion(&revised.id).unwrap();
    assert_eq!(current.quotes.len(), 3);
    assert_eq!(current.project_files, revised.project_files);
    assert!(current.global_files.is_empty());
    assert_eq!(current.reach, Reach::Project);
    let independent = reviews
        .review(request(home, "project", &["unrelated fresh evidence"]))
        .unwrap();
    wait(|| !reviews.busy());
    assert_eq!(reviews.suggestion(&revised.id).unwrap(), current);
    let unrelated = reviews.work.store.read().runs[&independent]
        .suggestions
        .clone();
    assert_eq!(unrelated.len(), 1);
    assert_ne!(unrelated[0], current.id);
    let accept = || Acceptance {
        folder: home.join("second"),
        ..choice(home, &current.id)
    };
    assert!(matches!(
        reviews.accept(accept(), &proposed),
        Err(ReviewError::SuggestionChanged)
    ));
    assert!(matches!(
        reviews.reject(&current.id, proposed.revision, Reach::Project),
        Err(ReviewError::SuggestionChanged)
    ));
    assert_eq!(reviews.suggestion(&current.id).unwrap(), current);
    reviews.accept(accept(), &current).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(
        fs::read_to_string(home.join("second/AGENTS.md")).unwrap(),
        "updated"
    );
    assert!(!home.join("project/AGENTS.md").exists());
    assert!(!home.join(".codex/AGENTS.md").exists());
    assert!(
        reviews
            .undo(&current.id, Conflicts::Ask)
            .unwrap()
            .is_reopened()
    );
    assert!(!home.join("second/AGENTS.md").exists());
    let returned = reviews.suggestion(&current.id).unwrap();
    assert_eq!(returned.drafts, current.drafts);
    assert_eq!(returned.turns, current.turns);
}

#[test]
fn restoring_the_original_global_plan_preserves_its_project_and_files() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.schema == Some(crate::material::SCHEMA) {
                let mut data = answer();
                data["suggestions"][0]["project_files"] = json!([]);
                result(data)
            } else {
                result(adjusted())
            }
        }),
    );
    let (_, id) = ready(home, &reviews);
    wait(|| !reviews.busy());
    let first = reviews.suggestion(&id).unwrap();
    let mut message = adjustment(home, first.clone(), Some("project"));
    message.message.clear();
    let project = send(&reviews, message).unwrap();
    let restored = reviews
        .update_draft(
            &id,
            project.revision,
            crate::DraftAction::Restore(1),
            |_| None,
        )
        .unwrap();
    assert_eq!(restored.reach, Reach::Global);
    assert_eq!(restored.project, first.project);
    assert_eq!(restored.global_files, first.global_files);
    assert_eq!(restored.drafts[2].author, DraftAuthor::User);
}
