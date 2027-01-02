use std::path::Path;
use std::sync::Arc;

use layerglass_core::model::FailureReason;
use serde_json::{Value, json};

use super::*;
use crate::Request;
use crate::fixture::*;
use crate::material::prepare;
use crate::model::{ReviewRun, RunState};
use crate::store::History;

/// Runs one review through the actual workflow. Reads sessions, sends material, checks the reply,
/// and writes the record.
fn review(book: &mut Book, home: &Path, id: &str, req: &Request, response: Value, state: RunState) {
    let material = prepare(req, book, None).unwrap();
    let mut coverage = coverage::snapshot(book, req, None);
    coverage::record(&mut coverage, &material.quotes);
    let suggestions = crate::verdict::Verdict {
        request: req,
        roots: &reading(home).roots,
        run: id,
        material: &material,
        now: 55,
        pending: &HashSet::new(),
    }
    .apply(book, crate::verdict::parse(&response.to_string()).unwrap());
    let run = ReviewRun {
        id: id.into(),
        place: req.place.clone(),
        started: 0,
        sessions: req.sessions.iter().map(|(row, _)| row.clone()).collect(),
        automatic: req.automatic,
        window: None,
        state,
    };
    let history = History {
        run,
        window: None,
        visible: false,
        suggestions,
        added: vec![],
        updated: vec![],
        completion: None,
        coverage,
        retry_of: None,
    };
    book.runs.insert(id.into(), Arc::new(history));
}

/// Marks the suggestion from the first review as applied at the time given by `at`.
fn change(book: &mut Book, reach: Reach, at: i64) -> String {
    let id = book.entries.keys().next().unwrap().clone();
    change_at(book, &id, reach, at);
    id
}

fn change_at(book: &mut Book, id: &str, reach: Reach, at: i64) {
    let s = &mut Arc::make_mut(book.entries.get_mut(id).unwrap()).suggestion;
    s.status = SuggestionStatus::Changed {
        note: String::new(),
        files: vec![],
        files_known: true,
    };
    s.reach = reach;
    s.updated = at;
}

fn nothing() -> Value {
    json!({"suggestions":[]})
}

#[test]
fn project_reviews_are_counted_independently_of_the_order_of_run_ids() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    for unknown in ["a", "z"] {
        let mut book = Book::default();
        let done = RunState::NothingFound;
        let first = request(home, "project", &["initial"]);
        review(&mut book, home, "b", &first, answer(), done.clone());
        let id = change(&mut book, Reach::Project, time(&first, 0));

        let mut local = request(home, "project", &["initial", "new"]);
        local.place.project = None;
        local.sessions[0].0.project = None;
        review(&mut book, home, unknown, &local, nothing(), done.clone());
        assert_eq!(follow_up(&book, &first, &id).sessions, 0);

        let later = request(home, "project", &["initial", "new"]);
        review(&mut book, home, "c", &later, nothing(), done.clone());
        review(&mut book, home, "d", &later, nothing(), done);
        assert_eq!(follow_up(&book, &later, &id).sessions, 1);
        change_at(&mut book, &id, Reach::Global, time(&first, 0));
        assert_eq!(follow_up(&book, &later, &id).sessions, 1);
    }
}

fn time(req: &Request, turn: usize) -> i64 {
    req.sessions[0].1.turns()[turn].time.unwrap()
}

fn follow_up(book: &Book, req: &Request, id: &str) -> FollowUp {
    all(book, &req.place, [id].into_iter()).remove(0)
}

#[test]
fn only_successful_reviews_of_later_words_count() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let mut book = Book::default();
    let first = request(home, "project", &["old"]);
    let done = RunState::NothingFound;
    review(&mut book, home, "one", &first, answer(), done.clone());
    let id = change(&mut book, Reach::Project, time(&first, 0));
    assert_eq!(follow_up(&book, &first, &id).sessions, 0);

    let later = request(home, "project", &["old", "new"]);
    let failed = RunState::Failed {
        reason: FailureReason::TimedOut,
        detail: String::new(),
    };
    review(&mut book, home, "two", &later, nothing(), failed);
    assert_eq!(follow_up(&book, &later, &id).sessions, 0);

    review(&mut book, home, "three", &later, nothing(), done);
    let result = follow_up(&book, &later, &id);
    assert_eq!(result.sessions, 1);
    assert!(result.quotes.is_empty() && result.again.is_none());
}

#[test]
fn a_repeat_is_reported_before_it_is_listed() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let mut book = Book::default();
    let mut req = request(home, "project", &["old", "new", "newer"]);
    let done = RunState::NothingFound;
    review(&mut book, home, "one", &req, answer(), done.clone());
    let id = change(&mut book, Reach::Project, time(&req, 0));

    req.automatic = true;
    let mut again = answer();
    again["suggestions"][0]["same_as"] = json!(id);
    again["suggestions"][0]["evidence"] = json!([1, 2]);
    review(&mut book, home, "two", &req, again.clone(), done.clone());
    let result = follow_up(&book, &req, &id);
    assert_eq!((result.sessions, result.again), (1, None));
    assert_eq!(result.quotes.len(), 1);
    assert_eq!(result.quotes[0].text, "new");

    again["suggestions"][0]["evidence"] = json!([2, 3]);
    review(&mut book, home, "three", &req, again, done);
    let result = follow_up(&book, &req, &id);
    let texts: Vec<_> = result.quotes.iter().map(|q| q.text.as_str()).collect();
    assert_eq!(texts, ["newer", "new"]);
    let listed = result.again.unwrap();
    assert_ne!(listed.id, id);
    assert!(listed.open);
    assert!(book.entries[&listed.id].visible);
}

#[test]
fn a_project_change_is_judged_by_that_project_and_a_global_one_by_all() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let mut book = Book::default();
    let first = request(home, "project", &["old"]);
    let done = RunState::NothingFound;
    review(&mut book, home, "one", &first, answer(), done.clone());
    let id = change(&mut book, Reach::Project, time(&first, 0));

    let other = request(home, "other", &["a", "b"]);
    let mut again = answer();
    again["suggestions"][0]["same_as"] = json!(id);
    again["suggestions"][0]["evidence"] = json!([2]);
    review(&mut book, home, "two", &other, again, done);
    let result = follow_up(&book, &first, &id);
    assert_eq!((result.sessions, result.quotes.len()), (0, 0));
    assert_eq!(result.again, None);

    change(&mut book, Reach::Global, time(&first, 0));
    let result = follow_up(&book, &first, &id);
    assert_eq!((result.sessions, result.quotes.len()), (1, 1));
    let listed = result.again.unwrap();
    assert_eq!(listed.id, "two-0");
    assert!(listed.open);
    assert_eq!(listed.project, other.sessions[0].0.project);

    let entry = Arc::make_mut(book.entries.get_mut(&listed.id).unwrap());
    entry.suggestion.status = SuggestionStatus::Rejected;
    let closed = follow_up(&book, &first, &id).again.unwrap();
    assert_eq!(closed.id, listed.id);
    assert!(!closed.open);
    assert_eq!(closed.project, listed.project);
}

#[test]
fn a_later_change_in_another_project_only_counts_if_global() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    for reach in [Reach::Project, Reach::Global] {
        let mut book = Book::default();
        let first = request(home, "a", &["initial"]);
        let done = RunState::NothingFound;
        review(&mut book, home, "one", &first, answer(), done.clone());
        let changed = time(&first, 0);
        let id = change(&mut book, Reach::Project, changed);

        let mut same = answer();
        same["suggestions"][0]["same_as"] = json!(id);
        same["suggestions"][0]["evidence"] = json!([2]);
        let b = request(home, "b", &["b", "b again"]);
        review(&mut book, home, "two", &b, same.clone(), done.clone());
        assert_eq!(book.entries["two-0"].suggestion.changed_before, None);
        change_at(&mut book, "two-0", reach, time(&b, 1) + 100);

        let a = request(home, "a", &["initial", "a again"]);
        review(&mut book, home, "three", &a, same, done);
        let result = follow_up(&book, &a, &id);
        if reach == Reach::Project {
            assert_eq!(result.quotes[0].text, "a again");
            let next = &book.entries["three-0"].suggestion;
            assert_eq!(next.changed_before, Some(changed));
            change_at(&mut book, "three-0", Reach::Project, time(&a, 1));
            assert!(follow_up(&book, &a, &id).quotes.is_empty());
        } else {
            assert!(result.quotes.is_empty());
            assert!(!book.entries.contains_key("three-0"));
        }
    }
}
