#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::fixture::*;
use crate::material::{change, prepare};
use serde_json::json;

fn apply(book: &mut Book, req: &Request, roots: &Roots, run: &str, response: Value) -> Vec<String> {
    let material = prepare(req, book, None).unwrap();
    let input = format!("Preface {{no}}\n```json\n{response}\n```\nDone");
    let rows = parse(&input).unwrap();
    Verdict {
        request: req,
        roots,
        run,
        material: &material,
        now: 55,
        pending: &HashSet::new(),
    }
    .apply(book, rows)
}

#[test]
fn automatic_repeats_across_projects_merge_and_recommend_global() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let mut first = request(dir.path(), "project", &["pnpm"]);
    first.automatic = true;
    let id = apply(&mut book, &first, &roots, "one", answer()).remove(0);
    assert!(!book.entries[&id].visible);
    let mut second = request(dir.path(), "other", &["again pnpm"]);
    second.automatic = true;
    let material = prepare(&second, &book, None).unwrap();
    assert!(material.text.contains(&id) && material.text.contains("seen once"));
    let mut response = answer();
    response["suggestions"][0]["reach"] = json!("global");
    response["suggestions"][0]["same_as"] = json!(id);
    apply(&mut book, &second, &roots, "two", response.clone());
    apply(&mut book, &second, &roots, "three", response);
    assert_eq!(book.entries.len(), 1);
    let entry = &book.entries[&id];
    assert!(entry.visible);
    assert_eq!(entry.suggestion.quotes.len(), 2);
    assert_eq!(entry.suggestion.recommended, Reach::Global);
    assert_eq!(entry.suggestion.project.as_ref().unwrap().name, "project");
    let prompt = change(
        &entry.suggestion,
        Reach::Global,
        &entry.suggestion.global_files,
    );
    assert!(prompt.starts_with(layerglass_core::agents::MARKER));
    assert!(prompt.contains("always use pnpm"));
}

#[test]
fn rejected_needs_new_evidence_and_changed_keeps_date() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let first = request(dir.path(), "project", &["a", "b"]);
    let id = apply(&mut book, &first, &roots, "a", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    assert!(apply(&mut book, &first, &roots, "b", response.clone()).is_empty());
    response["suggestions"][0]["evidence"] = json!([1, 2]);
    let new = apply(&mut book, &first, &roots, "c", response.clone()).remove(0);
    assert_eq!(book.entries[&new].suggestion.quotes.len(), 1);
    let previous = &mut Arc::make_mut(book.entries.get_mut(&new).unwrap()).suggestion;
    previous.status = SuggestionStatus::Changed {
        note: String::new(),
        files: vec![],
        files_known: true,
    };
    previous.updated = 43;
    response["suggestions"][0]["same_as"] = json!(new);
    let next = apply(&mut book, &first, &roots, "d", response).remove(0);
    assert_eq!(book.entries[&next].suggestion.changed_before, Some(43));
}

#[test]
fn fabricated_numbers_files_and_ids_are_dropped_and_one_sided_plan_wins() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let first = request(dir.path(), "project", &["a"]);
    let mut response = answer();
    response["suggestions"][0]["evidence"] = json!([0, -1, 2, 99]);
    assert!(apply(&mut book, &first, &roots, "a", response.clone()).is_empty());
    response["suggestions"][0]["evidence"] = json!([99, 1, 1]);
    response["suggestions"][0]["same_as"] = json!("unknown");
    assert!(apply(&mut book, &first, &roots, "b", response.clone()).is_empty());
    response["suggestions"][0]["same_as"] = Value::Null;
    response["suggestions"][0]["project_files"][0]["path"] = json!("../x");
    response["suggestions"][0]["why"] = json!("password=synthetic_value");
    let id = apply(&mut book, &first, &roots, "c", response.clone()).remove(0);
    let s = &book.entries[&id].suggestion;
    assert!(s.project_files.is_empty());
    assert_eq!(s.recommended, Reach::Global);
    assert_eq!(s.quotes.len(), 1);
    assert!(!format!("{s:?}").contains("synthetic_value"));
    response["suggestions"][0]["global_files"] = json!([]);
    assert!(apply(&mut book, &first, &roots, "d", response).is_empty());
    assert!(parse("{}").is_none());
    assert!(parse(r#"{"suggestions":[]}"#).unwrap().is_empty());
}

#[test]
fn only_evidence_after_the_last_change_counts_as_a_recurrence() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let req = request(dir.path(), "project", &["old", "new"]);
    let id = apply(&mut book, &req, &roots, "one", answer()).remove(0);
    let changed = req.sessions[0].1.turns()[0].time.unwrap();
    let old = &mut Arc::make_mut(book.entries.get_mut(&id).unwrap()).suggestion;
    old.status = SuggestionStatus::Changed {
        note: String::new(),
        files: vec![],
        files_known: true,
    };
    old.updated = changed;
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    assert!(apply(&mut book, &req, &roots, "two", response.clone()).is_empty());
    response["suggestions"][0]["evidence"] = json!([1, 2]);
    let next = apply(&mut book, &req, &roots, "three", response).remove(0);
    let s = &book.entries[&next].suggestion;
    assert_eq!(s.changed_before, Some(changed));
    assert_eq!(s.quotes.len(), 1);
    assert_eq!(s.quotes[0].text, "new");
}

#[test]
fn failed_suggestion_reopens_with_new_evidence() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let req = request(dir.path(), "project", &["first", "second"]);
    let id = apply(&mut book, &req, &roots, "one", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Failed {
        reason: layerglass_core::model::FailureReason::TimedOut,
        detail: String::new(),
        files: vec![],
        files_known: true,
    };
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    response["suggestions"][0]["evidence"] = json!([2]);
    assert_eq!(
        apply(&mut book, &req, &roots, "two", response),
        std::slice::from_ref(&id)
    );
    let s = &book.entries[&id].suggestion;
    assert_eq!(s.status, SuggestionStatus::Open);
    assert_eq!(s.quotes.len(), 2);
}

#[test]
fn another_reference_to_the_same_rejected_id_reuses_the_open_recurrence() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let req = request(dir.path(), "project", &["first", "second"]);
    let id = apply(&mut book, &req, &roots, "a", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    response["suggestions"][0]["evidence"] = json!([2]);
    apply(&mut book, &req, &roots, "b", response.clone());
    apply(&mut book, &req, &roots, "c", response);
    assert_eq!(
        book.entries
            .values()
            .filter(|entry| entry.suggestion.status == SuggestionStatus::Open)
            .count(),
        1
    );
}

#[test]
fn a_second_rejection_still_excludes_the_first_rejected_quote() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let req = request(dir.path(), "project", &["first", "second"]);
    let id = apply(&mut book, &req, &roots, "a", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    response["suggestions"][0]["evidence"] = json!([2]);
    let second = apply(&mut book, &req, &roots, "b", response.clone()).remove(0);
    Arc::make_mut(book.entries.get_mut(&second).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    response["suggestions"][0]["same_as"] = json!(second);
    response["suggestions"][0]["evidence"] = json!([1]);
    assert!(apply(&mut book, &req, &roots, "c", response).is_empty());
}

#[test]
fn a_tie_between_projects_keeps_the_file_plan_in_either_evidence_order() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut req = request(
        dir.path(),
        "project",
        &["context", "second project correction"],
    );
    let other = request(dir.path(), "other", &["first project correction"]);
    req.place.project = None;
    req.folders.extend(other.folders);
    req.sessions.extend(other.sessions);
    let quotes = prepare(&req, &Book::default(), None).unwrap().quotes;
    assert_eq!(quotes[0].text, "first project correction");
    assert_eq!(quotes[2].text, "second project correction");
    let mut plans = Vec::new();
    for evidence in [[3, 1], [1, 3]] {
        let mut book = Book::default();
        let mut response = answer();
        response["suggestions"][0]["evidence"] = json!(evidence);
        response["suggestions"][0]["global_files"] = json!([]);
        let ids = apply(&mut book, &req, &roots, "a", response);
        if let Some(id) = ids.first() {
            let entry = &book.entries[id];
            assert_eq!(entry.suggestion.project.as_ref().unwrap().name, "other");
            assert_eq!(
                entry.project.as_deref(),
                Some(dir.path().join("other").canonicalize().unwrap().as_path())
            );
        }
        plans.push(ids.len());
    }
    assert_eq!(plans, [1, 1]);
}

#[test]
fn two_new_automatic_sightings_after_a_rejection_become_visible_together() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let req = request(dir.path(), "project", &["first"]);
    let id = apply(&mut book, &req, &roots, "a", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    for project in ["second", "third"] {
        let mut req = request(dir.path(), project, &["another occurrence"]);
        req.automatic = true;
        let mut response = answer();
        response["suggestions"][0]["same_as"] = json!(id);
        apply(&mut book, &req, &roots, project, response);
    }
    let counts: Vec<_> = book
        .entries
        .values()
        .filter(|entry| entry.suggestion.status == SuggestionStatus::Open)
        .map(|entry| (entry.visible, entry.suggestion.quotes.len()))
        .collect();
    assert_eq!(counts, [(true, 2)]);
}

#[test]
fn a_rewritten_turn_is_new_evidence_even_if_the_position_is_reused() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let first = request(dir.path(), "project", &["first correction"]);
    let id = apply(&mut book, &first, &roots, "a", answer()).remove(0);
    Arc::make_mut(book.entries.get_mut(&id).unwrap())
        .suggestion
        .status = SuggestionStatus::Rejected;
    let revised = request(
        dir.path(),
        "project",
        &["new correction after rewriting the turn"],
    );
    assert_eq!(first.sessions[0].0.id, revised.sessions[0].0.id);
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(id);
    let ids = apply(&mut book, &revised, &roots, "b", response);
    assert_eq!(ids.len(), 1);
    assert_eq!(
        book.entries[&ids[0]].suggestion.quotes[0].text,
        "new correction after rewriting the turn"
    );
}

#[test]
fn later_majorities_do_not_move_or_expand_a_verified_project_plan() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let original = request(dir.path(), "project", &["first"]);
    let id = apply(&mut book, &original, &roots, "a", answer()).remove(0);
    let initial = book.entries[&id].clone();
    let others = request(dir.path(), "other", &["second", "third"]);
    let mut response = answer();
    let row = &mut response["suggestions"][0];
    row["same_as"] = json!(id);
    row["evidence"] = json!([1, 2]);
    row["project_files"][0]["path"] = json!("other.md");
    apply(&mut book, &others, &roots, "b", response);
    let entry = &book.entries[&id];
    assert_eq!(entry.suggestion.quotes.len(), 3);
    assert_eq!(entry.suggestion.project, initial.suggestion.project);
    assert_eq!(entry.project, initial.project);
    assert_eq!(
        entry.suggestion.project_files,
        initial.suggestion.project_files
    );
    assert!(!entry.suggestion.global_files.is_empty());
    assert_eq!(entry.suggestion.recommended, Reach::Project);
}

#[test]
fn another_projects_local_plan_can_add_evidence_but_cannot_replace_the_target() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let original = request(dir.path(), "project", &["first"]);
    let mut response = answer();
    response["suggestions"][0]["global_files"] = json!([]);
    let id = apply(&mut book, &original, &roots, "a", response.clone()).remove(0);
    let initial = book.entries[&id].clone();
    let other = request(dir.path(), "other", &["second"]);
    response["suggestions"][0]["same_as"] = json!(id);
    response["suggestions"][0]["project_files"][0]["path"] = json!("other.md");
    assert_eq!(
        apply(&mut book, &other, &roots, "b", response),
        std::slice::from_ref(&id)
    );
    let entry = &book.entries[&id];
    assert_eq!(entry.suggestion.quotes.len(), 2);
    assert_eq!(entry.project, initial.project);
    assert_eq!(
        entry.suggestion.project_files,
        initial.suggestion.project_files
    );
}

#[test]
fn repeated_proposals_resolve_the_same_first_id_after_reloading() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let input = request(
        dir.path(),
        "project",
        &["first", "second", "third", "fourth"],
    );
    let first = apply(&mut book, &input, &roots, "a", answer()).remove(0);
    let mut id = first.clone();
    for (run, number) in [("b", 2), ("c", 3)] {
        Arc::make_mut(book.entries.get_mut(&id).unwrap())
            .suggestion
            .status = SuggestionStatus::Rejected;
        let mut response = answer();
        response["suggestions"][0]["title"] = json!(run);
        response["suggestions"][0]["same_as"] = json!(id);
        response["suggestions"][0]["evidence"] = json!([number]);
        id = apply(&mut book, &input, &roots, run, response).remove(0);
        assert_eq!(book.entries[&id].first, first);
    }
    for entry in book.entries.values_mut() {
        let saved = serde_json::to_string(entry.as_ref()).unwrap();
        *entry = Arc::new(serde_json::from_str(&saved).unwrap());
    }
    let mut response = answer();
    response["suggestions"][0]["same_as"] = json!(first);
    response["suggestions"][0]["evidence"] = json!([1, 2, 3, 4]);
    assert_eq!(
        apply(&mut book, &input, &roots, "d", response),
        std::slice::from_ref(&id)
    );
    let quotes = &book.entries[&id].suggestion.quotes;
    assert_eq!(
        quotes.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(),
        ["fourth", "third"]
    );
}

#[test]
fn changing_only_a_masked_value_and_the_title_does_not_create_new_evidence() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let mut book = Book::default();
    let input = request(dir.path(), "project", &["use API_KEY=synthetic_value"]);
    let id = apply(&mut book, &input, &roots, "one", answer()).remove(0);
    let mut input = request(dir.path(), "project", &["use API_KEY=another_value"]);
    input.sessions[0].0.title = "renamed".into();
    apply(&mut book, &input, &roots, "two", answer());
    let quotes = &book.entries[&id].suggestion.quotes;
    assert_eq!(quotes.len(), 1);
    assert!(!quotes[0].text.contains("synthetic_value"));
}

#[test]
fn a_known_id_and_a_matching_title_cannot_cross_a_setup_or_tool_boundary() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    for same_tool in [false, true] {
        let mut book = Book::default();
        let old = request(dir.path(), "project", &["one"]);
        let id = apply(&mut book, &old, &roots, "first", answer()).remove(0);
        Arc::make_mut(book.entries.get_mut(&id).unwrap())
            .suggestion
            .status = SuggestionStatus::Rejected;
        let mut new = request(dir.path(), "project", &["one"]);
        if same_tool {
            new.place.setup = "unrelated setup".into();
        } else {
            new.place.tool = layerglass_core::model::ToolId::ClaudeCode;
            new.agent.tool = new.place.tool;
        }
        let material = prepare(&new, &book, None).unwrap();
        assert!(!material.existing.contains(&id));
        let mut response = answer();
        response["suggestions"][0]["same_as"] = json!(id);
        assert!(apply(&mut book, &new, &roots, "explicit", response).is_empty());
        let next = apply(&mut book, &new, &roots, "implicit", answer()).remove(0);
        assert_ne!(book.entries[&id].first, book.entries[&next].first);
        assert_eq!(
            book.entries[&id].suggestion.status,
            SuggestionStatus::Rejected
        );
        assert_eq!(
            book.entries[&next].suggestion.status,
            SuggestionStatus::Open
        );
    }
}

#[test]
fn only_new_evidence_reopens_an_edited_failure_without_pending_changes() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let roots = reading(dir.path()).roots;
    let req = request(dir.path(), "project", &["first", "second"]);
    for (number, partial, reopen) in [(1, false, false), (2, true, false), (2, false, true)] {
        let mut book = Book::default();
        let id = apply(&mut book, &req, &roots, "one", answer()).remove(0);
        let entry = Arc::make_mut(book.entries.get_mut(&id).unwrap());
        entry.revised = true;
        let s = &mut entry.suggestion;
        s.project_files[0].change = "keep my wording".into();
        s.global_files.clear();
        s.record_draft(crate::model::DraftAuthor::User);
        s.updated = 12;
        s.status = SuggestionStatus::Failed {
            reason: layerglass_core::model::FailureReason::TimedOut,
            detail: String::new(),
            files: if partial {
                vec!["AGENTS.md".into()]
            } else {
                vec![]
            },
            files_known: true,
        };
        let old = s.clone();
        let mut response = answer();
        response["suggestions"][0]["same_as"] = json!(id);
        response["suggestions"][0]["evidence"] = json!([number]);
        let material = prepare(&req, &book, None).unwrap();
        let pending = partial.then_some(id.clone()).into_iter().collect();
        Verdict {
            request: &req,
            roots: &roots,
            run: "two",
            material: &material,
            now: 55,
            pending: &pending,
        }
        .apply(&mut book, parse(&response.to_string()).unwrap());
        let s = &book.entries[&id].suggestion;
        assert!(s.same_draft(&old));
        assert_eq!(s.drafts, old.drafts);
        assert_eq!(s.quotes.len(), number);
        if reopen {
            assert_eq!(s.status, SuggestionStatus::Open);
            assert_eq!(s.updated, 55);
        } else {
            assert_eq!(s.status, old.status);
            assert_eq!(s.updated, 12);
        }
    }
}
