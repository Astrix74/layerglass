#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;

fn says_reviewed(reviews: &Reviews, input: &Request) -> bool {
    let (row, session) = &input.sessions[0];
    reviews.state(&input.place).reviewed.iter().any(|span| {
        row.id == span.session
            && session
                .summary()
                .last_active
                .zip(span.through)
                .is_some_and(|(t, through)| t <= through)
    })
}

#[test]
fn manual_review_stops_at_the_snapshot_already_read() {
    use std::io::Write;
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let before = request(home, "project", &["Already read"]);
    let mut current = request(home, "project", &["Already read"]);
    let prompt = Arc::new(Mutex::new(String::new()));
    let sent = prompt.clone();
    let reviews = open(
        home,
        Arc::new(move |job, _, _| {
            *sent.lock().unwrap() = job.prompt.to_owned();
            ok()
        }),
    );
    let time: String = rusqlite::Connection::open_in_memory()
        .unwrap()
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| {
            r.get(0)
        })
        .unwrap();
    let row = json!({"timestamp":time, "type":"event_msg", "payload":{
        "type":"item_completed","turn_id":"next","item":{"type":"UserMessage","id":"new",
        "content":[{"type":"text","text":"Added while reading"}]}
    }});
    let path = home.join(".codex/sessions/2026/12/01/rollout-project.jsonl");
    writeln!(
        fs::OpenOptions::new().append(true).open(path).unwrap(),
        "{row}"
    )
    .unwrap();
    current.sessions[0].1.read(&|| false).unwrap();
    assert_eq!(current.sessions[0].1.counts().messages, 2);
    reviews.review(before).unwrap();
    wait(|| !reviews.busy());
    let text = prompt.lock().unwrap();
    assert!(text.contains("Already read") && !text.contains("Added while reading"));
    assert!(
        !says_reviewed(&reviews, &current),
        "the second message was marked as reviewed even though only the first was sent"
    );
}

#[test]
fn a_turn_without_a_timestamp_stays_unreviewed() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut input = request(
        home,
        "project",
        &["Earlier message without a timestamp", "New message"],
    );
    let path = home.join(".codex/sessions/2026/12/01/rollout-project.jsonl");
    let log = fs::read_to_string(&path)
        .unwrap()
        .replace("2026-12-01T09:00:01.000Z", "");
    fs::write(path, log).unwrap();
    input.sessions[0].1.read(&|| false).unwrap();
    input.automatic = true;
    let place = input.place.clone();
    let turns = input.sessions[0].1.turns();
    assert_eq!(turns[0].time, None);
    let window = ReviewWindow {
        after: 0,
        through: turns[1].time.unwrap(),
    };
    let material =
        crate::material::prepare(&input, &crate::store::Book::default(), Some(window)).unwrap();
    assert_eq!(material.quotes.len(), 1);
    assert_eq!(material.quotes[0].text, "New message");
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    reviews
        .begin(&place, Some(window), None, None, Ok(input))
        .unwrap();
    wait(|| !reviews.busy());
    let span = &reviews.state(&place).reviewed[0];
    assert!(
        span.through.is_none(),
        "the earlier message wasn't sent, but the review covered {span:?}"
    );
}

#[test]
fn retry_connects_the_first_and_last_completed_intervals() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let input = || {
        let mut req = request(
            home,
            "project",
            &["First turn", "Second turn", "Third turn"],
        );
        req.automatic = true;
        req
    };
    let sample = input();
    let place = &sample.place;
    let times: Vec<_> = sample.sessions[0]
        .1
        .turns()
        .iter()
        .map(|turn| turn.time.unwrap())
        .collect();
    let runs = AtomicUsize::new(0);
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            if runs.fetch_add(1, Ordering::SeqCst) == 1 {
                Ok(Answer::default())
            } else {
                ok()
            }
        }),
    );
    let run = |after, through| {
        let window = ReviewWindow { after, through };
        let id = reviews
            .begin(place, Some(window), None, None, Ok(input()))
            .unwrap()
            .unwrap();
        wait(|| !reviews.busy());
        id
    };
    run(0, times[0]);
    let failed = run(times[0], times[1]);
    run(times[1], times[2]);
    assert!(!says_reviewed(&reviews, &sample));
    reviews.retry(&failed, |_, _| Ok(input())).unwrap();
    wait(|| !reviews.busy());
    drop(reviews);
    let reviews = open(home, Arc::new(|_, _, _| unreachable!()));
    assert!(!reviews.work.store.read().runs[&failed].visible);
    assert!(
        says_reviewed(&reviews, &sample),
        "review coverage still has a gap after all three reviews succeeded: {:?}",
        reviews.state(place).reviewed
    );
}

#[test]
fn pending_counts_follow_the_visible_suggestion_across_setups() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(
        home,
        Arc::new(|job, _, _| {
            if job.task.kind == TaskKind::Change {
                fs::write(job.task.folder.join("AGENTS.md"), "applied").unwrap();
            }
            ok()
        }),
    );
    let run = |input: Request| {
        let place = input.place.clone();
        reviews.review(input).unwrap();
        wait(|| !reviews.busy());
        place
    };
    let a = run(request(home, "first", &["Change it once"]));
    let b = run(request(home, "project", &["Change it again"]));
    let id = reviews.state(&a).suggestions[0].id.clone();
    assert_eq!(reviews.state(&b).suggestions[0].id, id);
    let alt = run(request(
        &home.join("second-home"),
        "other",
        &["Another setup"],
    ));
    let count = |place: &ReviewPlace| PendingCount {
        tool: place.tool,
        setup: place.setup.clone(),
        count: 1,
    };
    assert_ne!(a.setup, alt.setup);
    assert_eq!(reviews.pending().len(), 2);
    assert_eq!(reviews.state(&a).elsewhere, [count(&alt)]);
    assert_eq!(reviews.state(&alt).elsewhere, [count(&a)]);
    reviews.reject(&id, 0, Reach::Project).unwrap();
    assert_eq!(reviews.pending(), [count(&alt)]);
    reviews.reopen(&id).unwrap();
    let mut chosen = choice(home, &id);
    chosen.folder = home.join("first");
    reviews.accept_current(chosen).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(reviews.pending(), [count(&alt)]);
    assert!(reviews.undo(&id, Conflicts::Ask).unwrap().is_reopened());
    fs::remove_dir(home.join("first")).unwrap();
    let machine = ReviewPlace {
        project: None,
        ..a.clone()
    };
    assert_eq!(reviews.state(&machine).suggestions[0].id, id);
    assert_eq!(reviews.state(&b).elsewhere, [count(&alt)]);
    assert_eq!(reviews.state(&alt).elsewhere, [count(&a)]);
    assert_eq!(reviews.pending().len(), 2);
}

#[test]
fn the_budget_cannot_hide_an_omission_later_in_the_file() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let filler = "甲".repeat(3900);
    let mut messages = vec![filler.as_str(); 55];
    messages.push("Earlier message written later");
    let mut input = request(home, "project", &messages);
    let path = home.join(".codex/sessions/2026/12/01/rollout-project.jsonl");
    let log = fs::read_to_string(&path)
        .unwrap()
        .replace("2026-12-01T09:00:01.000Z", "2026-12-01T09:01:01.000Z");
    fs::write(path, log).unwrap();
    input.sessions[0].1.read(&|| false).unwrap();
    let material = crate::material::prepare(&input, &crate::store::Book::default(), None).unwrap();
    assert!(material.quotes.len() < messages.len());
    assert!(material.quotes.iter().any(|q| q.turn == 0));
    let mut coverage = crate::coverage::snapshot(&crate::store::Book::default(), &input, None);
    crate::coverage::record(&mut coverage, &material.quotes);
    assert!(
        !coverage[&input.sessions[0].0.id].unsent.is_empty(),
        "only {}/{} messages were sent, but none were recorded as unsent",
        material.quotes.len(),
        messages.len()
    );
}

#[test]
fn failed_session_keeps_retry_when_the_budget_excludes_it() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let first = AtomicBool::new(true);
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            if first.swap(false, Ordering::SeqCst) {
                Ok(Answer::default())
            } else {
                ok()
            }
        }),
    );
    let input = request(home, "first", &["Original session"]);
    let place = input.place.clone();
    let old = reviews.review(input).unwrap();
    wait(|| !reviews.busy());
    let mut both = request(home, "first", &["Original session"]);
    let large = "乙".repeat(3900);
    let other = request(home, "second", &[large.as_str(); 55]);
    let only_sent = other.sessions[0].0.clone();
    both.place.project = None;
    both.sessions.extend(other.sessions);
    both.folders.extend(other.folders);
    let new = reviews.review(both).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(
        reviews.work.store.read().runs[&new].run.sessions,
        [only_sent]
    );
    assert!(
        reviews.state(&place).runs.iter().any(|r| r.id == old),
        "the retry option disappeared even though no messages from the original session were sent"
    );
}

#[test]
fn appending_keeps_earlier_coverage_but_rewriting_a_long_input_invalidates_it() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let reviews = open(home, Arc::new(|_, _, _| ok()));
    let head = "甲".repeat(3500);
    let original = format!("{head}旧");
    let edited = format!("{head}新");
    reviews
        .review(request(home, "project", &[&original]))
        .unwrap();
    wait(|| !reviews.busy());
    for (first, complete) in [(&original, true), (&edited, false)] {
        let mut input = request(home, "project", &[first, "Next message"]);
        let place = input.place.clone();
        input.automatic = true;
        let turns = input.sessions[0].1.turns();
        let window = ReviewWindow {
            after: turns[0].time.unwrap(),
            through: turns[1].time.unwrap(),
        };
        reviews
            .begin(&place, Some(window), None, None, Ok(input))
            .unwrap();
        wait(|| !reviews.busy());
        assert_eq!(
            reviews.state(&place).reviewed[0].through.is_some(),
            complete
        );
    }
}

#[test]
fn a_failed_delivery_records_the_batch_but_does_not_complete_coverage() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let runs = AtomicUsize::default();
    let reviews = open(
        home,
        Arc::new(move |_, _, _| {
            if runs.fetch_add(1, Ordering::SeqCst) == 0 {
                ok()
            } else {
                Ok(Answer::default())
            }
        }),
    );
    reviews
        .review(request(home, "project", &["Previous turn"]))
        .unwrap();
    wait(|| !reviews.busy());
    let input = request(home, "project", &["Previous turn", "New message"]);
    let session = input.sessions[0].0.id.clone();
    let place = input.place.clone();
    let id = reviews.review(input).unwrap();
    wait(|| !reviews.busy());
    assert_eq!(reviews.state(&place).reviewed[0].through, None);
    let book = reviews.work.store.read();
    let evidence = &book.runs[&id].coverage[&session];
    assert!(evidence.unsent.is_empty());
    assert_eq!(serde_json::to_string(&evidence.sent).unwrap(), "[[0,1]]");
}
