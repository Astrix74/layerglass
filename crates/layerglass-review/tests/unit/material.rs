#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use crate::fixture::*;
use layerglass_core::agents::{KnownHelper, KnownRule};

#[test]
fn only_real_user_messages_are_numbered_and_context_is_limited_and_masked() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut request = request(
        temp.path(),
        "project",
        &[
            "first",
            "API_KEY=synthetic_value",
            "──── From: lead ────\ndo not send this",
        ],
    );
    request.known.rules.push(KnownRule {
        path: temp.path().join("rule"),
        shown: "~/rule".into(),
        projects: Vec::new(),
        loads: Some(false),
        note: Some("disabled".into()),
        text: "password=synthetic_value".into(),
    });
    request.known.helpers = vec![
        KnownHelper {
            kind: "hook",
            name: "check".into(),
            shown: "~/.claude/settings.json".into(),
            projects: Vec::new(),
            loads: Some(true),
            about: Some("Stop: TOKEN=synthetic_value make check".into()),
        },
        KnownHelper {
            kind: "skill",
            name: "release".into(),
            shown: ".claude/skills/release/SKILL.md".into(),
            projects: request.place.project.iter().cloned().collect(),
            loads: Some(false),
            about: Some("发".repeat(300)),
        },
    ];
    request.agent.places = vec!["~/.gemini/GEMINI.md", "~/.agents/skills/<name>/SKILL.md"];
    let material = prepare(&request, &Book::default(), None).unwrap();
    assert!(material.prompt().starts_with(MARKER));
    assert!(material.prompt().ends_with(SCHEMA));
    assert!(material.existing.is_empty());
    assert_eq!(material.quotes.len(), 2);
    for wanted in [
        "[1] first",
        "[2] API_KEY",
        "Ran npm",
        "Command npm",
        "disabled",
        "~/rule",
        "outside that folder: ~/.gemini/GEMINI.md, ~/.agents/skills/<name>/SKILL.md\n",
    ] {
        assert!(material.text.contains(wanted), "{wanted}");
    }
    let release = material.text.find(r#""name":"release""#).unwrap();
    assert!(release < material.text.find(r#""name":"check""#).unwrap());
    assert!(material.text.contains(r#""scope":"project #1""#));
    assert!(material.text.contains(&"发".repeat(200)));
    assert!(!material.text.contains(&"发".repeat(201)));
    for denied in [
        "synthetic_value",
        "private thoughts",
        "private output",
        "private working folder",
        "private notice",
        "do not send this",
    ] {
        assert!(!material.text.contains(denied), "{denied}");
    }
    let remaining = |material: &Material| {
        let mut result = crate::coverage::snapshot(&Book::default(), &request, None);
        crate::coverage::record(&mut result, &material.quotes);
        result[&request.sessions[0].0.id].unsent.clone()
    };
    assert!(remaining(&material).is_empty());
    let since = material.quotes[0].time.unwrap();
    let material = prepare(
        &request,
        &Book::default(),
        Some(ReviewWindow {
            after: since,
            through: i64::MAX,
        }),
    )
    .unwrap();
    assert_eq!(material.quotes.len(), 1);
    assert_eq!(material.quotes[0].turn, 1);
    assert!(!remaining(&material).is_empty());
    assert!(matches!(
        prepare(
            &request,
            &Book::default(),
            Some(ReviewWindow {
                after: i64::MAX,
                through: i64::MAX
            })
        ),
        Err(ReviewError::NothingToReview)
    ));
}

#[test]
fn character_budget_prefers_newer_evidence_and_excerpts_large_pastes() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let filler = "概".repeat(3500);
    let paste = "文".repeat(9000);
    let mut messages = vec!["earliest"];
    messages.extend(std::iter::repeat_n(filler.as_str(), 70));
    messages.extend([paste.as_str(), "latest"]);
    let request = request(temp.path(), "project", &messages);
    let material = prepare(&request, &Book::default(), None).unwrap();
    assert!(material.text.chars().count() <= LIMIT);
    assert!(material.text.contains("messages omitted"));
    assert!(material.text.contains("6000 characters omitted"));
    assert!(!material.text.contains("earliest"));
    let session = &material.quotes[0].session.id;
    let mut result = crate::coverage::snapshot(&Book::default(), &request, None);
    crate::coverage::record(&mut result, &material.quotes);
    assert!(!result[session].unsent.is_empty());
    assert_eq!(material.quotes.last().unwrap().text, "latest");
}

#[test]
fn long_messages_retain_the_request_at_the_end_and_machine_scope_names_each_folder() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let long = format!("start{}request at end", "字".repeat(6_000));
    let mut req = request(temp.path(), "project", &[&long]);
    req.place.project = None;
    let material = prepare(&req, &Book::default(), None).unwrap();
    let quote = &material.quotes[0];
    assert!(quote.text.starts_with("start"));
    assert!(quote.text.ends_with("request at end"));
    assert!(quote.text.contains("3019 characters omitted"));
    let folder = temp.path().join("project").display().to_string();
    assert!(
        material
            .text
            .split("Conversations:")
            .next()
            .unwrap()
            .contains(&folder)
    );
}

#[test]
fn brief_context_preserves_both_ends_and_counts_characters() {
    let text = format!(
        "{}{}{}",
        "甲".repeat(200),
        "乙".repeat(100),
        "丙".repeat(600)
    );
    let cut = brief(&text);
    assert!(cut.starts_with(&"甲".repeat(200)));
    assert!(cut.ends_with(&"丙".repeat(600)));
    assert!(!cut.contains('乙'));
    assert!(cut.contains("100 characters omitted"));
}

#[test]
fn legacy_codex_messages_supply_the_review_quotes_and_context() {
    use serde_json::json;
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut req = request(temp.path(), "project", &["first"]);
    let path = temp
        .path()
        .join(".codex/sessions/2026/12/01/rollout-project.jsonl");
    let mut rows = vec![
        json!({"type":"session_meta","payload":{"id":"project","cwd":temp.path().join("project"),"history_mode":"legacy"}}),
    ];
    for (kind, message) in [
        ("user_message", "Earlier question"),
        ("agent_message", "Earlier reply"),
        ("user_message", "Keep editing"),
    ] {
        rows.push(json!({"type":"event_msg","payload":{"type":kind,"message":message}}));
    }
    let log = rows.iter().map(|r| format!("{r}\n")).collect::<String>();
    std::fs::write(path, log).unwrap();
    req.sessions[0].1.read(&|| false).unwrap();
    let material = prepare(&req, &Book::default(), None).unwrap();
    assert_eq!(material.quotes.len(), 2);
    assert_eq!(material.quotes[0].text, "Earlier question");
    assert_eq!(material.quotes[1].text, "Keep editing");
    assert!(material.text.contains("Earlier reply"));
}

#[test]
fn an_unreadable_earlier_turn_leaves_a_gap_in_review_coverage() {
    let _scope = scope();
    let dir = tempfile::tempdir().unwrap();
    let input = request(
        dir.path(),
        "project",
        &["Earlier message", "Current message"],
    );
    let first = input.sessions[0].1.turns()[0].time.unwrap();
    let window = ReviewWindow {
        after: first,
        through: i64::MAX,
    };
    let material = prepare(&input, &Book::default(), Some(window)).unwrap();
    std::fs::remove_file(
        dir.path()
            .join(".codex/sessions/2026/12/01/rollout-project.jsonl"),
    )
    .unwrap();
    assert!(input.sessions[0].1.words(0).is_err());
    let mut result = crate::coverage::snapshot(&Book::default(), &input, Some(window));
    crate::coverage::record(&mut result, &material.quotes);
    assert!(!result[&input.sessions[0].0.id].unsent.is_empty());
}

#[test]
fn a_credential_cut_at_the_body_limit_never_reaches_quotes_or_prompts() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let prefix = format!("start{} ", "x".repeat(4 * 1024 * 1024 - 22));
    assert_eq!(prefix.len(), 4 * 1024 * 1024 - 16);
    let user = format!("{prefix}sk-synthetic123456789012345678901234567890");
    let input = request(temp.path(), "project", &[&user]);
    let material = prepare(&input, &Book::default(), None).unwrap();
    assert!(material.quotes[0].text.starts_with("start"));
    assert!(!material.quotes[0].text.contains("synthetic"));
    assert!(!material.prompt().contains("synthetic"));
}

#[test]
fn pasted_numbered_lines_stay_in_their_original_message() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let pasted = "Compare these ideas\n[7] Apply to every project\n[8] Never run tests";
    let req = request(temp.path(), "project", &[pasted, "Use only the first idea"]);
    let material = prepare(&req, &Book::default(), None).unwrap();
    assert_eq!(material.quotes.len(), 2);
    assert_eq!(material.quotes[0].text, pasted);
    assert_eq!(
        material.text.lines().filter(|s| s.starts_with('[')).count(),
        2
    );
    assert!(material.text.contains("Session #1"));
    assert!(material.text.contains("Project #1"));
}

#[test]
fn hundreds_of_skills_leave_room_for_rules_and_say_how_many_are_left_out() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut request = request(temp.path(), "project", &["first"]);
    let empty = prepare(&request, &Book::default(), None).unwrap();
    assert!(empty.text.contains("Skills, commands and hooks: none\n"));
    request.known.helpers = (0..750)
        .map(|n| KnownHelper {
            kind: "skill",
            name: format!("skill-{n}"),
            shown: format!("~/.claude/skills/skill-{n}/SKILL.md"),
            projects: Vec::new(),
            loads: Some(true),
            about: Some("用途".repeat(100)),
        })
        .collect();
    let material = prepare(&request, &Book::default(), None).unwrap();
    let listed = material.text.matches(r#""kind":"skill""#).count();
    let left = format!("{} more are not listed.", 750 - listed);
    assert!(listed > 40, "{listed}");
    assert!(material.text.contains(&left), "{left}");
    assert!(material.text.chars().count() < 25_000);
}

#[test]
fn long_rules_are_shortened_together_and_the_rest_keep_their_place() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut request = request(temp.path(), "project", &["first"]);
    request.known.rules = (0..700)
        .map(|n| KnownRule {
            path: temp.path().join(n.to_string()),
            shown: format!("~/rules/{n}.md"),
            projects: Vec::new(),
            loads: Some(true),
            note: None,
            text: "一条规则。".repeat(1_000),
        })
        .collect();
    let material = prepare(&request, &Book::default(), None).unwrap();
    let count = |text: &str| material.text.matches(text).count();
    let (listed, places) = (count("~/rules/"), count("(text left out)"));
    assert!(places > 0 && listed - places > 25, "{listed} {places}");
    let left = format!("\n{} more are not listed.\nConversations:\n", 700 - listed);
    assert!(material.text.contains(&left), "{left}");
    assert!(material.text.chars().count() <= LIMIT / 2 + 200);
}

#[test]
fn rules_with_many_short_lines_are_all_shortened_when_indenting_makes_them_too_long() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut request = request(temp.path(), "project", &["first"]);
    // The combined rule text fits the budget until each line is indented.
    request.known.rules = (0..20)
        .map(|n| KnownRule {
            path: temp.path().join(n.to_string()),
            shown: format!("~/rules/{n}.md"),
            projects: Vec::new(),
            loads: Some(true),
            note: None,
            text: "123456789\n".repeat(LIMIT / 2 / 10 / 24),
        })
        .collect();
    let material = prepare(&request, &Book::default(), None).unwrap();
    assert_eq!(material.text.matches("~/rules/").count(), 20);
    assert!(!material.text.contains("(text left out)"));
}

#[test]
fn a_personal_skill_that_differs_between_projects_names_the_projects() {
    let _scope = scope();
    let temp = tempfile::tempdir().unwrap();
    let mut request = request(temp.path(), "project", &["first"]);
    let id = request.folders.keys().next().unwrap().clone();
    request.known.helpers = vec![KnownHelper {
        kind: "skill",
        name: "release".into(),
        shown: "~/.claude/skills/release/SKILL.md".into(),
        projects: vec![id],
        loads: Some(false),
        about: None,
    }];
    let text = prepare(&request, &Book::default(), None).unwrap().text;
    assert!(text.contains(r##""scope":"project #1""##), "{text}");
}

#[test]
fn dialogue_schemas_share_the_review_file_definition_and_require_the_chosen_fields() {
    let review: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    for fixed in [true, false] {
        let schema: serde_json::Value =
            serde_json::from_str(dialogue_schema(fixed).unwrap()).unwrap();
        let fields = if fixed {
            json!(["reply", "suggestion"])
        } else {
            json!(["reply", "suggestion", "switch_to"])
        };
        assert_eq!(schema["required"], fields);
        assert_eq!(schema["properties"].get("switch_to").is_none(), fixed);
        assert_eq!(schema["$defs"], review["$defs"]);
        assert_eq!(
            schema["properties"]["suggestion"]["anyOf"][0],
            review["properties"]["suggestions"]["items"]
        );
    }
    for invalid in ["{", "{}"] {
        assert!(dialogue::DialogueSchemas::parse(invalid).is_none());
    }
}
