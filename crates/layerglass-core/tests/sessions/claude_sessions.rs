//! Tests how Claude Code session records identify speakers, steps, and changed files, and how the
//! reader handles incomplete records.
// Appends to and deletes records only in temporary directories.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;

use crate::fixture::no_database;
use crate::fixtures::Fixture;
use crate::matches::search;
use layerglass_core::model::{
    PartKind, RuleNow, SessionStep, SessionTurn, Speaker, StepFilter, StepKind, StepStatus,
};
use layerglass_core::{Error, Scan, Session, SessionList, model::SessionSummary, scan};
use serde_json::{Value, json};

const TIME: &str = "2026-12-01T08:00:";

/// A session transcript with the tool's common fields added to each line.
struct Transcript {
    cwd: String,
    lines: Vec<String>,
}

impl Transcript {
    fn new(f: &Fixture) -> Self {
        Self {
            cwd: f.path("shop").display().to_string(),
            lines: Vec::new(),
        }
    }

    fn row(&mut self, kind: &str, mut row: Value) -> &mut Self {
        let second = self.lines.len();
        let base = json!({
            "parentUuid": null, "isSidechain": false, "type": kind, "timestamp": format!("{TIME}{second:02}.000Z"),
            "cwd": self.cwd, "version": "2.1.358", "gitBranch": "coupon"
        });
        for (key, value) in base.as_object().unwrap() {
            row.as_object_mut()
                .unwrap()
                .entry(key)
                .or_insert(value.clone());
        }
        self.lines.push(row.to_string());
        self
    }

    fn user(&mut self, text: &str) -> &mut Self {
        self.row(
            "user",
            json!({"message": {"role": "user", "content": text}, "promptSource": "sdk"}),
        )
    }

    fn assistant(&mut self, block: Value) -> &mut Self {
        self.row(
            "assistant",
            json!({"message": {"role": "assistant", "model": "claude-opus", "content": [block]}}),
        )
    }

    fn call(&mut self, id: &str, name: &str, input: Value) -> &mut Self {
        self.assistant(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
    }

    fn result(&mut self, id: &str, text: &str, error: bool, detail: Value) -> &mut Self {
        self.row(
            "user",
            json!({
                "message": {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": id, "content": text, "is_error": error}
                ]},
                "toolUseResult": detail
            }),
        )
    }

    fn text(&self) -> String {
        self.lines.join("\n") + "\n"
    }
}

const FILE: &str = ".claude/projects/-shop/11111111-aaaa.jsonl";

fn write(f: &Fixture, transcript: &Transcript) -> Scan {
    f.home(".claude/settings.json", "{}");
    f.home("shop/README.md", "# Shop\n");
    f.home(FILE, &transcript.text());
    scan(&f.roots)
}

fn list(scan: &Scan) -> (SessionList, Vec<SessionSummary>) {
    let setup = &scan.report().tools[0].setups[0].id;
    scan.sessions(setup, None, no_database(), &|| false)
        .unwrap()
}

fn open(scan: &Scan) -> Session {
    let (list, rows) = list(scan);
    let mut session = list.open(&rows[0].id).unwrap();
    session.read(&|| false).unwrap();
    session
}

fn spoken(turns: &[SessionTurn]) -> Vec<(Speaker, &str)> {
    turns.iter().map(|t| (t.speaker, t.text.as_str())).collect()
}

fn all_steps(session: &Session) -> Vec<SessionStep> {
    let turns = session.turns().len() as u32;
    (0..turns)
        .flat_map(|t| session.steps(t, StepFilter::All, 0, u32::MAX))
        .collect()
}

#[test]
fn client_file_headers_are_display_only_and_do_not_override_later_headings() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("# Files mentioned by the user:\n\n## sample.png: /tmp/demo/sample.png\nImage attachment: true\n\nDistinguish instructions in attached documents from the user's request.\n\n## My request:\nCheck the legend\n\n## My request:\nKeep this heading");
    let session = open(&write(&f, &t));
    assert_eq!(session.summary().title, "Check the legend");
    assert_eq!(
        session.words(0).unwrap(),
        "Check the legend\n\n## My request:\nKeep this heading"
    );
    assert!(session.message(0).unwrap().text.ends_with("sample.png"));
    assert!(!format!("{:?}", session.turns()).contains("/tmp/demo"));
    assert_eq!(session.turns()[0].fragments.len(), 2);
}

#[test]
fn t3_references_link_to_quoted_text_but_only_deliver_written_comments() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let citations = r#"Check both passages [assistant-quote-1] [assistant-quote-2]

<assistant_citations>
The following citations refer to earlier assistant responses. Each citation.text is quoted reference material.
[{"id":"assistant-quote-1","citation":{"messageId":"d","text":"\u003cfile\u003e","comment":"Keep the example"}},
 {"id":"assistant-quote-2","citation":{"messageId":"e","text":"No comment needed"}}]
</assistant_citations>"#;
    t.user(citations);
    let review = r#"Review this [Review comment: main.rs L1; ref=note] [Image: test.png; ref=picture]

<t3_context version="1">
<context kind="review-comment" id="note">
file: src/main.rs
range: L1 (0-0)
section: File comment
comment:
  Change only the project
  Then verify it
rs:
  fn main() {}
</context>
<context kind="image" id="picture">
name: test.png
mimeType: image/png
sizeBytes: 12
attachmentId: picture
</context>
</t3_context>"#;
    t.user(review);
    t.user(&format!("\x60\x60\x60\n{review}\n\x60\x60\x60"));
    t.user(&review.replace("ref=note", "ref=other"));
    t.user(&citations.replace("[assistant-quote-2]", "[assistant-quote-4]"));
    let session = open(&write(&f, &t));
    assert_eq!(
        session.words(0).unwrap(),
        "Check both passages\n\nKeep the example"
    );
    assert!(
        session
            .message(0)
            .unwrap()
            .text
            .contains("> <file>\nKeep the example")
    );
    assert_eq!(
        session.words(1).unwrap(),
        "Review this\n\nChange only the project\nThen verify it"
    );
    assert!(session.message(1).unwrap().text.contains("fn main() {}"));
    assert!(session.message(1).unwrap().text.contains("test.png"));
    assert_eq!(session.turns()[1].fragments.len(), 3);
    assert!(session.words(2).unwrap().contains("t3_context"));
    assert_eq!(
        session.message(3).unwrap().text,
        review.replace("ref=note", "ref=other")
    );
    assert!(session.words(3).unwrap().is_empty());
    assert!(session.words(4).unwrap().is_empty());
}

/// Pasted content doesn't count as the user's own words. If the closing tag ID doesn't match, the
/// original text stays visible.
#[test]
fn pasted_text_is_kept_apart_from_what_the_user_typed() {
    use layerglass_core::model::MessageFragment;

    let f = Fixture::new();
    let paste = "Look at this\n<pasted_content id=\"a1\">\nlog </pasted_content id=\"b2\"> end\n</pasted_content id=\"a1\">\nWhy did it fail?";
    let broken = "<pasted_content id=\"a1\">\nNo closing tag";
    let mut t = Transcript::new(&f);
    t.user(paste).user(broken);
    let session = open(&write(&f, &t));
    let turns = session.turns();
    let typed = "Look at this\n\nWhy did it fail?";
    assert_eq!(turns[0].text, typed);
    assert_eq!(
        turns[0].fragments,
        [
            MessageFragment::Request { text: typed.into() },
            MessageFragment::Pasted {
                text: "log </pasted_content id=\"b2\"> end".into()
            },
        ]
    );
    assert_eq!(session.words(0).unwrap(), typed);
    assert!(turns[1].fragments.is_empty());
    assert_eq!(turns[1].text, broken);
}

#[test]
fn only_what_the_person_typed_counts_as_the_person() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Add promo codes to checkout")
        .user("──── From: worker-1 ────\nDone")
        .user("Continue where you left off.")
        .row("user", json!({"message": {"content": "<task-notification>\n<task-id>7</task-id>\n<summary>Check complete</summary>\n</task-notification>"}, "origin": {"kind": "task-notification"}, "promptSource": "system"}))
        .row("user", json!({"message": {"content": "Image description"}, "isMeta": true}))
        .row("user", json!({"message": {"content": "<local-command-stdout>ok</local-command-stdout>"}}))
        .row("user", json!({"message": {"content": "<command-name>/advisor</command-name>\n<command-args>opus</command-args>"}}))
        .row("attachment", json!({"attachment": {"type": "queued_command", "commandMode": "prompt", "prompt": [{"type": "text", "text": "Don't use npm"}]}}))
        .row("attachment", json!({"attachment": {"type": "queued_command", "commandMode": "task-notification", "origin": {"kind": "task-notification"}, "prompt": "Background notification"}}))
        .call("q", "AskUserQuestion", json!({"questions": [{"question": "Continue?"}]}))
        .result("q", "answered", false, json!({"answers": {"Continue?": "Continue"}}));
    let session = open(&write(&f, &t));
    assert_eq!(
        spoken(&session.turns()),
        [
            (Speaker::User, "Add promo codes to checkout"),
            (Speaker::Agent, "──── From: worker-1 ────\nDone"),
            (Speaker::Automatic, "Continue where you left off."),
            (Speaker::Automatic, "Check complete"),
            (Speaker::User, "/advisor opus"),
            (Speaker::Interjection, "Don't use npm"),
            (Speaker::Answer, "Continue? → Continue"),
        ]
    );
    assert_eq!(session.counts().messages, 4);
}

#[test]
fn a_long_request_is_named_by_its_first_paragraph_and_each_turn_shows_the_last_reply() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Migrate the cart,\nall four components\n\n1. Write tests first")
        .assistant(json!({"type": "text", "text": "I'll check the code first"}))
        .call("r", "Read", json!({"file_path": "cart.ts"}))
        .result("r", "", false, json!({}))
        .assistant(json!({"type": "text", "text": "Five steps,\neach with its own commit"}))
        .user("Go ahead");
    let session = open(&write(&f, &t));
    assert_eq!(
        session.summary().title,
        "Migrate the cart, all four components"
    );
    let turns = session.turns();
    let replies: Vec<_> = turns.iter().map(|turn| turn.reply.as_str()).collect();
    assert_eq!(replies, ["Five steps, each with its own commit", ""]);
}

#[test]
fn a_secret_cut_by_a_blank_line_is_masked_in_titles_and_replies() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let key = "-----BEGIN PRIVATE KEY-----\nMIIEsynthetic\n\nsecondhalf\n-----END PRIVATE KEY-----";
    t.user(&format!("Look at this\n{key}"))
        .assistant(json!({"type": "text", "text": format!("## 结果\n\n内容是：\n\n{key}")}));
    let session = open(&write(&f, &t));
    let turn = &session.turns()[0];
    for text in [&session.summary().title, &turn.text, &turn.reply] {
        assert!(
            !text.contains("synthetic") && !text.contains("secondhalf"),
            "{text}"
        );
    }
    assert!(turn.reply.starts_with("内容是："), "{}", turn.reply);
}

#[test]
fn answers_and_refusals_are_the_persons_words_too() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start")
        .call("q", "AskUserQuestion", json!({"questions": [{"question": "Can we combine order discounts?"}]}))
        .result("q", "answered", false, json!({"answers": {"Can we combine order discounts?": "No"}}))
        .call("b", "Bash", json!({"command": "npm install zod"}))
        .result("b", "The user doesn't want to proceed with this tool use. To tell you how to proceed, the user said:\nUse pnpm\n\nNote: The user's next message may contain a correction.", true, json!("Error"));
    let session = open(&write(&f, &t));
    let turns = session.turns();
    assert_eq!(
        spoken(&turns)[1..],
        [
            (Speaker::Answer, "Can we combine order discounts? → No"),
            (Speaker::Answer, "Use pnpm")
        ]
    );
    assert_eq!(session.words(2).unwrap(), "Use pnpm");
    let steps = all_steps(&session);
    assert_eq!(steps[1].status, StepStatus::Denied);
    assert_eq!(session.counts().failures, 0);
}

#[test]
fn turn_duration_includes_work_before_a_queued_prompt() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "Bash", json!({"command":"build"}))
        .result("a", "done", false, json!({}))
        .row(
            "attachment",
            json!({"attachment":{"type":"queued_command","commandMode":"prompt","prompt":"again"}}),
        )
        .assistant(json!({"type":"text","text":"ok"}));
    let mut resumed = open(&write(&f, &t));
    assert_eq!(resumed.info().working, Some(3000));
    t.row(
        "system",
        json!({"subtype":"turn_duration","durationMs":5000}),
    );
    let mut file = OpenOptions::new().append(true).open(f.path(FILE)).unwrap();
    writeln!(file, "{}", t.lines.last().unwrap()).unwrap();
    resumed.read(&|| false).unwrap();
    assert_eq!(resumed.info().working, Some(5000));
    let groups = resumed.turns();
    assert_eq!(groups[0].duration, Some(2000));
    assert_eq!(groups[1].duration, Some(3000));
    let fresh = open(&scan(&f.roots));
    assert_eq!(fresh.turns(), groups);
    assert_eq!(fresh.info(), resumed.info());
}

#[test]
fn each_step_shows_its_kind_result_and_time() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let file = f.path("shop/src/pricing.ts").display().to_string();
    t.user("Start")
        .row("assistant", json!({"thinkingDurationMs": 6000, "message": {"model": "claude-opus", "content": [{"type": "thinking", "thinking": "Check if the price includes tax"}]}}))
        .assistant(json!({"type": "thinking", "thinking": "", "signature": "x"}))
        .call("r", "Read", json!({"file_path": file}))
        .result("r", "1\tconst rate = 0.1", false, json!({"type": "text", "file": {"filePath": file}}))
        .call("c", "Bash", json!({"command": "pnpm test\ncheckout", "description": "Run tests"}))
        .result("c", "Exit code 1\nFAIL checkout", true, json!("Error: Exit code 1\nFAIL checkout"))
        .call("m", "mcp__docs__search", json!({"query": "zod"}))
        .assistant(json!({"type": "text", "text": "Fixed"}))
        .row("assistant", json!({"message": {"model": "claude-haiku", "content": []}}))
        .row("system", json!({"subtype": "api_error", "error": {"message": "Overloaded"}}))
        .user("[Request interrupted by user]");
    let session = open(&write(&f, &t));
    let steps = all_steps(&session);
    let seen: Vec<_> = steps
        .iter()
        .map(|s| (s.kind, s.title.as_str(), s.status))
        .collect();
    assert_eq!(
        seen,
        [
            (
                StepKind::Thinking,
                "Check if the price includes tax",
                StepStatus::Done
            ),
            (StepKind::Thinking, "", StepStatus::Done),
            (StepKind::Read, "src/pricing.ts", StepStatus::Done),
            (StepKind::Command, "pnpm test checkout", StepStatus::Failed),
            (StepKind::Mcp, "zod", StepStatus::Unfinished),
            (StepKind::Reply, "Fixed", StepStatus::Done),
            (StepKind::ModelChange, "claude-haiku", StepStatus::Done),
            (StepKind::ServiceError, "Overloaded", StepStatus::Done),
            (StepKind::Interruption, "", StepStatus::Done),
        ]
    );
    assert_eq!(
        (steps[0].duration, steps[0].has_content),
        (Some(6000), true)
    );
    assert!(!steps[1].has_content);
    assert_eq!(
        (steps[3].exit_code, steps[3].duration),
        (Some(1), Some(1000))
    );
    let turn = &session.turns()[0];
    assert_eq!(
        (
            turn.tally.commands,
            turn.tally.failures,
            turn.tally.thinking
        ),
        (1, 1, 2)
    );
    assert_eq!(turn.duration, Some(11_000));
    let parts = session.parts(3, false).unwrap();
    assert_eq!(parts[0].kind, PartKind::Command);
    assert_eq!(parts[0].text, "pnpm test\ncheckout");
    assert_eq!(
        (parts[1].kind, parts[1].text.as_str()),
        (PartKind::Output, "Exit code 1\nFAIL checkout")
    );
}

#[test]
fn changed_files_include_those_a_command_changed() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let path = |name: &str| f.path("shop").join(name).display().to_string();
    let hunk = |lines: &[&str]| json!([{"oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 2, "lines": lines}]);
    t.user("Change the price")
        .call("e", "Edit", json!({"file_path": path("a.ts")}))
        .result("e", "ok", false, json!({"filePath": path("a.ts"), "structuredPatch": hunk(&["-old", "+new", "+more"])}))
        .call("w", "Write", json!({"file_path": path("b.ts")}))
        .result("w", "ok", false, json!({"type": "create", "filePath": path("b.ts"), "content": "one\ntwo\n", "structuredPatch": []}))
        .call("s", "Bash", json!({"command": "sed -i '' s/1/2/ a.ts && rm c.ts"}))
        .result("s", "", false, json!({"stdout": "", "bashEditDiff": {
            "files": [{"filePath": path("a.ts"), "hunks": hunk(&["-1", "+2"])}, {"filePath": path("c.ts"), "hunks": [], "deleted": true}],
            "changedFiles": [path("a.ts"), path("c.ts"), path("d.ts")], "createdFiles": [path("d.ts")], "deletedFiles": [path("c.ts")]
        }}));
    let session = open(&write(&f, &t));
    let files = session.files();
    let seen: Vec<_> = files
        .iter()
        .map(|f| {
            (
                f.path.as_str(),
                f.added,
                f.removed,
                f.created,
                f.deleted,
                f.steps.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("a.ts", 3, 2, false, false, [0, 2].as_slice()),
            ("b.ts", 2, 0, true, false, [1].as_slice()),
            ("c.ts", 0, 0, false, true, [2].as_slice()),
            ("d.ts", 0, 0, true, false, [2].as_slice()),
        ]
    );
    let steps = all_steps(&session);
    assert_eq!((steps[0].added, steps[0].removed), (Some(2), Some(1)));
    assert_eq!(steps[2].title, "sed -i '' s/1/2/ a.ts && rm c.ts");
    let parts = session.parts(0, false).unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].file.as_deref(), Some("a.ts"));
    assert_eq!(parts[0].text, "@@ -1,1 +1,2 @@\n-old\n+new\n+more\n");
    assert_eq!(session.parts(1, false).unwrap()[0].text, "+one\n+two\n");
}

#[test]
fn steps_can_be_filtered_and_found_from_a_changed_file() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let file = f.path("shop/a.ts").display().to_string();
    let patch = json!({"filePath": file, "structuredPatch": [{"lines": ["+x"], "newStart": 1, "newLines": 1}]});
    t.user("First task")
        .call("a", "Bash", json!({"command": "ls"}))
        .result("a", "ok", false, json!({}))
        .user("Second task")
        .call("b", "Edit", json!({"file_path": file}))
        .result("b", "ok", false, patch)
        .call("c", "Bash", json!({"command": "pnpm test"}))
        .result("c", "Exit code 1", true, json!("Error"));
    let session = open(&write(&f, &t));
    let numbers = |turn, filter| {
        let steps = session.steps(turn, filter, 0, 10);
        steps.iter().map(|s| (s.number, s.turn)).collect::<Vec<_>>()
    };
    assert_eq!(numbers(1, StepFilter::All), [(1, 1), (2, 1)]);
    assert_eq!(numbers(1, StepFilter::Edits), [(1, 1)]);
    assert_eq!(numbers(1, StepFilter::Failures), [(2, 1)]);
    assert_eq!(numbers(0, StepFilter::Failures), []);
    assert_eq!(numbers(0, StepFilter::Commands), [(0, 0)]);
    assert_eq!(session.steps(1, StepFilter::All, 1, 10)[0].number, 2);
    let changes = session.file_steps(0);
    assert_eq!(
        (changes.len(), changes[0].number, changes[0].turn),
        (1, 1, 1)
    );
    assert!(session.file_steps(9).is_empty());
}

#[test]
fn a_compaction_keeps_its_summary_and_starts_no_turn() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start")
        .row("system", json!({"subtype": "compact_boundary", "compactMetadata": {"durationMs": 900}}))
        .row("user", json!({"isCompactSummary": true, "message": {"content": "This session is being continued"}}));
    let session = open(&write(&f, &t));
    assert_eq!(session.turns().len(), 1);
    let steps = all_steps(&session);
    assert_eq!(
        (steps[0].kind, steps[0].duration),
        (StepKind::Compaction, Some(900))
    );
    assert_eq!(
        session.parts(0, false).unwrap()[0].text,
        "This session is being continued"
    );
}

#[test]
fn two_names_for_one_log_give_one_session() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start");
    let scan = write(&f, &t);
    std::fs::hard_link(
        f.path(FILE),
        f.path(".claude/projects/-shop/22222222-bbbb.jsonl"),
    )
    .unwrap();
    let (_, rows) = list(&scan);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Start");
}

#[test]
fn subagents_belong_to_the_session_that_started_them() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Check the call sites")
        .call(
            "a",
            "Agent",
            json!({"description": "Find total()", "prompt": "…"}),
        )
        .result(
            "a",
            "done",
            false,
            json!({"agentId": "a1", "status": "completed"}),
        );
    let mut child = Transcript::new(&f);
    child.row(
        "user",
        json!({"isSidechain": true, "message": {"content": "Find calls to total()"}}),
    );
    f.home(
        ".claude/projects/-shop/11111111-aaaa/subagents/agent-a1.jsonl",
        &child.text(),
    );
    f.home(
        ".claude/projects/-shop/11111111-aaaa/subagents/agent-a1.meta.json",
        r#"{"description":"Find total()"}"#,
    );
    let scan = write(&f, &t);
    let (list, rows) = list(&scan);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].subagents, 1);
    let children = list.read_subagents(&rows[0].id, &|| false);
    assert_eq!(children[0].title, "Find total()");
    let steps = all_steps(&open(&scan));
    assert_eq!(steps[0].subagent.as_ref(), Some(&children[0].id));
    let mut inside = list.open(&children[0].id).unwrap();
    inside.read(&|| false).unwrap();
    assert_eq!(inside.turns()[0].speaker, Speaker::Agent);
}

#[test]
fn sessions_are_matched_to_a_project_by_the_folder_written_inside() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("in shop");
    let mut other = Transcript::new(&f);
    other.cwd = f.path("blog").display().to_string();
    other.user("in blog");
    f.home("blog/README.md", "# Blog\n");
    f.home(".claude/projects/-shop/22222222-bbbb.jsonl", &other.text());
    f.home(
        ".claude/projects/-shop/33333333-cccc.jsonl",
        "{\"type\":\"mode\",\"mode\":\"x\"}\n",
    );
    let scan = write(&f, &t);
    let setup = &scan.report().tools[0].setups[0].id;
    assert_eq!(list(&scan).1.len(), 2);
    let shop = layerglass_core::project_id(&f.path("shop"));
    let (_, rows) = scan
        .sessions(setup, Some(&shop), no_database(), &|| false)
        .unwrap();
    assert_eq!(
        rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["in shop"]
    );
    assert_eq!(rows[0].branch.as_deref(), Some("coupon"));
    assert!(scan.sessions("s0", None, no_database(), &|| false).is_err());
}

#[test]
fn the_list_shows_the_last_recorded_time_before_counting() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Message 1");
    for _ in 0..40 {
        t.assistant(json!({"type": "text", "text": "很长的回复".repeat(1_000)}));
    }
    t.user("Last message");
    let scan = write(&f, &t);
    let (list, rows) = list(&scan);
    assert!(rows[0].counts.is_none());
    let mut session = list.open(&rows[0].id).unwrap();
    session.read(&|| false).unwrap();
    assert_eq!(rows[0].last_active, session.summary().last_active);
}

#[test]
fn the_list_shows_the_latest_model_branch_and_version() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Message 1");
    for _ in 0..40 {
        t.assistant(json!({"type": "text", "text": "很长的回复".repeat(1_000)}));
    }
    t.row(
        "assistant",
        json!({
            "version": "2.1.400", "gitBranch": "main",
            "message": {"role": "assistant", "model": "claude-sonnet", "content": [{"type": "text", "text": "Ready."}]},
        }),
    );
    let scan = write(&f, &t);
    let (list, rows) = list(&scan);
    let latest = |row: &SessionSummary| {
        (
            row.model.clone(),
            row.branch.clone(),
            row.version.clone(),
            row.size,
        )
    };
    let shown = latest(&rows[0]);
    let expected = ["claude-sonnet", "main", "2.1.400"].map(|text| Some(text.to_owned()));
    assert_eq!(
        [shown.0.clone(), shown.1.clone(), shown.2.clone()],
        expected
    );
    assert_eq!(shown.3, Some(t.text().len() as u64));
    let mut session = list.open(&rows[0].id).unwrap();
    session.read(&|| false).unwrap();
    assert_eq!(latest(&session.summary()), shown);
}

#[test]
fn a_growing_file_is_read_from_where_it_stopped_and_an_unfinished_line_waits() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Message 1");
    let mut session = open(&write(&f, &t));
    let mut more = Transcript::new(&f);
    more.user("Message 2");
    let line = more.text();
    let (start, end) = line.split_at(line.len() / 2);
    let mut file = OpenOptions::new().append(true).open(f.path(FILE)).unwrap();
    file.write_all(start.as_bytes()).unwrap();
    session.read(&|| false).unwrap();
    assert_eq!(session.turns().len(), 1);
    assert_eq!(session.damaged(), 0);
    assert!(session.unknown().is_empty());
    file.write_all(end.as_bytes()).unwrap();
    session.read(&|| false).unwrap();
    assert_eq!(session.turns()[1].text, "Message 2");
    assert_eq!(session.words(1).unwrap(), "Message 2");
}

#[test]
fn deleting_one_log_clears_its_turns_and_leaves_the_other_session_readable() {
    let f = Fixture::new();
    let mut first = Transcript::new(&f);
    let mut second = Transcript::new(&f);
    first.user("First paragraph");
    second.user("Second paragraph");
    f.home(".claude/projects/-shop/22222222-bbbb.jsonl", &second.text());
    let scan = write(&f, &first);
    let (sessions, rows) = list(&scan);
    let find = |title| {
        sessions
            .open(&rows.iter().find(|row| row.title == title).unwrap().id)
            .unwrap()
    };
    let mut removed = find("First paragraph");
    removed.read(&|| false).unwrap();
    assert_eq!(removed.words(0).unwrap(), "First paragraph");
    std::fs::remove_file(f.path(FILE)).unwrap();
    assert!(matches!(
        removed.read(&|| false),
        Err(layerglass_core::SessionError::SessionGone)
    ));
    assert!(removed.turns().is_empty());
    let mut remaining = find("Second paragraph");
    remaining.read(&|| false).unwrap();
    assert_eq!(remaining.words(0).unwrap(), "Second paragraph");
    let (_, rows) = list(&scan);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, remaining.id());
}

#[test]
fn a_replaced_file_is_read_again_and_old_positions_are_refused() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("old").call("r", "Read", json!({"file_path": "/x"}));
    let mut session = open(&write(&f, &t));
    let mut next = Transcript::new(&f);
    next.user("new");
    std::fs::remove_file(f.path(FILE)).unwrap();
    f.home("elsewhere", "keeps the old inode busy");
    f.home(FILE, &next.text());
    assert!(matches!(
        session.parts(0, false),
        Err(Error::FileChanged { .. })
    ));
    session.read(&|| false).unwrap();
    assert_eq!(spoken(&session.turns()), [(Speaker::User, "new")]);
}

#[test]
fn damaged_and_unknown_records_are_counted_and_the_rest_still_shows() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start");
    t.lines.push("{\"type\":\"user\",".into());
    t.lines
        .push(json!({"type": "brand-new", "x": 1}).to_string());
    t.user("Continue");
    let session = open(&write(&f, &t));
    assert_eq!(session.turns().len(), 2);
    assert_eq!(session.damaged(), 1);
    assert_eq!(session.unknown().get("brand-new"), Some(&1));
}

#[test]
fn loaded_rules_are_compared_with_the_files_on_disk() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let path = |name: &str| f.path(name).display().to_string();
    t.user("Start").row(
        "attachment",
        json!({"attachment": {"type": "instructions", "files": [
            {"path": path(".claude/CLAUDE.md"), "type": "User", "content": "Use Chinese\n"},
            {"path": path("shop/CLAUDE.md"), "type": "Project", "content": "Use pnpm"},
            {"path": path("shop/gone.md"), "type": "Project", "content": "Old rule"}
        ]}}),
    );
    f.home(".claude/CLAUDE.md", "Use Chinese\n");
    f.home("shop/CLAUDE.md", "Use pnpm instead of npm\n");
    let session = open(&write(&f, &t));
    let rules = session.rules();
    let seen: Vec<_> = rules.iter().map(|r| (r.path.as_str(), r.now)).collect();
    assert_eq!(
        seen,
        [
            ("~/.claude/CLAUDE.md", RuleNow::Same),
            ("CLAUDE.md", RuleNow::Changed),
            ("gone.md", RuleNow::Missing)
        ]
    );
    assert_eq!(session.rule_text(2).unwrap().text, "Old rule");
}

#[test]
fn secrets_are_masked_everywhere_a_session_is_shown() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let key = format!("sk-ant-api03-{}", "a1B2".repeat(12));
    let env = f.path("shop/.env").display().to_string();
    let source = f.path("shop/app.conf");
    t.user(&format!("Use this {key}"))
        .assistant(json!({"type": "thinking", "thinking": format!("The key is {key}")}))
        .call("c", "Bash", json!({"command": format!("export SHOP_TOKEN=hunter2hunter2 && curl -H 'x-api-key: {key}' https://x")}))
        .result("c", &format!("DB_PASSWORD=correct-horse\nAuthorization: Bearer {key}\n{{\"apiKey\": \"zz-very-secret\"}}"), false, json!({"stdout": ""}))
        .call("r", "Read", json!({"file_path": env}))
        .result("r", "1\tPLAIN=looks-harmless", false, json!({"type": "text"}))
        .call("e", "Edit", json!({"file_path":source}))
        .result("e", "ok", false, json!({"filePath":source, "structuredPatch":[{"oldStart":1,"oldLines":0,"newStart":1,"newLines":1,"lines":[format!("+value = {key}")]}]}))
        .row("custom-title", json!({"customTitle":format!("Check {key}")}));
    let scan = write(&f, &t);
    let (_, rows) = list(&scan);
    let session = open(&scan);
    assert_eq!(rows[0].title, "Check ••••••••");
    assert_eq!(session.summary().title, rows[0].title);
    assert!(all_steps(&session)[1].title.contains("••••••••"));
    let mut shown = format!(
        "{:?}{:?}{:?}",
        session.summary(),
        session.turns(),
        all_steps(&session)
    );
    shown += &session.words(0).unwrap();
    for whole in [false, true] {
        for (step, kind) in [
            (0, PartKind::Prose),
            (1, PartKind::Output),
            (2, PartKind::Output),
            (3, PartKind::Diff),
        ] {
            let parts = session.parts(step, whole).unwrap();
            let body = parts.iter().find(|part| part.kind == kind).unwrap();
            assert!(body.text.contains("••••••••"));
            if kind == PartKind::Diff {
                assert!(body.text.contains("+value = ••••••••"));
            }
            shown += &format!("{parts:?}");
        }
    }
    for secret in [
        key.as_str(),
        "hunter2hunter2",
        "correct-horse",
        "zz-very-secret",
        "looks-harmless",
    ] {
        assert!(!shown.contains(secret));
        assert!(search(&session, secret).is_empty());
    }
}

#[test]
fn a_late_model_name_only_replaces_usage_already_assigned_to_that_model() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let usage =
        |id, output| json!({"message":{"id":id,"model":"a","usage":{"output_tokens":output}}});
    t.user("go").row("assistant", usage("one", 10)).row(
        "assistant",
        json!({"message":{"id":"two","usage":{"output_tokens":2}}}),
    );
    let mut resumed = open(&write(&f, &t));
    assert_eq!(resumed.info().tokens.unwrap().output, 12);
    assert_eq!(resumed.info().models[0].tokens.unwrap().output, 10);
    let mut file = OpenOptions::new().append(true).open(f.path(FILE)).unwrap();
    for output in [5_u64, 6] {
        t.row("assistant", usage("two", output));
        writeln!(file, "{}", t.lines.last().unwrap()).unwrap();
        resumed.read(&|| false).unwrap();
        let info = resumed.info();
        assert_eq!(info.tokens.unwrap().output, 10 + output);
        assert_eq!(resumed.turns()[0].tokens, info.tokens);
        assert_eq!(info.models[0].tokens, info.tokens);
    }
    let fresh = open(&scan(&f.roots));
    assert_eq!(fresh.info(), resumed.info());
    assert_eq!(fresh.turns(), resumed.turns());
}

#[test]
fn session_info_counts_each_reply_once_across_compaction_and_resume() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let reply = |id: &str, model: &str, output: u64| {
        json!({
            "effort":"high", "message":{"model":model,"id":id,"content":[],
            "usage":{"input_tokens":10,"cache_creation_input_tokens":3,"cache_read_input_tokens":7,"output_tokens":output}}
        })
    };
    t.row(
        "user",
        json!({"entrypoint":"cli","permissionMode":"plan","message":{"content":"Start"}}),
    )
    .row("assistant", reply("a", "opus", 1))
    .row("system", json!({"subtype":"compact_boundary"}))
    .row("cost-state", json!({"totalCostUSD":0.1}))
    .row("assistant", reply("b", "sonnet", 4))
    .row("assistant", reply("a", "opus", 6))
    .row(
        "assistant",
        json!({"message":{"model":"<synthetic>","content":[]}}),
    )
    .row(
        "assistant",
        json!({"isSidechain":true,"message":{"model":"other","usage":{"output_tokens":100}}}),
    )
    .row("permission-mode", json!({"permissionMode":"default"}))
    .row(
        "assistant",
        json!({"perTurnEffort":"low","message":{"model":"opus","content":[]}}),
    )
    .user("[Request interrupted by user]")
    .row("cost-state", json!({"totalCostUSD":0.1234567}));
    let mut session = open(&write(&f, &t));
    let info = session.info();
    assert_eq!(info.native_id, "11111111-aaaa");
    assert_eq!(info.home, "~/.claude");
    assert_eq!(
        info.models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["opus", "sonnet"]
    );
    assert_eq!(info.efforts, ["high", "low"]);
    assert_eq!(info.permissions, ["plan", "default"]);
    assert_eq!(info.opened_from.as_deref(), Some("cli"));
    assert_eq!(info.interruptions, 1);
    assert_eq!(info.cost, Some(123457));
    assert_eq!(
        info.tokens,
        Some(layerglass_core::model::TokenUse {
            input: 26,
            cached: 14,
            output: 10,
            thinking: None
        })
    );
    let mut file = OpenOptions::new().append(true).open(f.path(FILE)).unwrap();
    let mut repeated = reply("a", "opus", 6);
    repeated["type"] = json!("assistant");
    writeln!(file, "{repeated}").unwrap();
    session.read(&|| false).unwrap();
    assert_eq!(session.info(), info);
}

#[test]
fn search_reads_full_words_and_replies_but_only_visible_step_titles() {
    use crate::matches::Hit;
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let long = "行".repeat(1_500_000);
    t.user(&format!("{long}中文Needle 口令 API_KEY=secret-in-message"))
        .call("c","Bash",json!({"command":"echo 中文NEEDLE PASSWORD=secret-in-title"}))
        .result("c","中文Needle 仅输出",false,json!({}))
        .assistant(json!({"type":"thinking","thinking":format!("{}仅思考","甲".repeat(400))}))
        .assistant(json!({"type":"text","text":format!("{long}中文needle API_KEY=secret-in-reply")}))
        .user("──── From: lead ────\n中文Needle")
        .user("Next group")
        .row("assistant",json!({"message":{"content":[{"type":"text","text":"第一块"},{"type":"text","text":"第二块中文Needle"}]}}));
    let session = open(&write(&f, &t));
    assert_eq!(
        search(&session, "中文nEEdLe"),
        [
            Hit {
                turn: 0,
                words: true,
                steps: vec![0, 2]
            },
            Hit {
                turn: 2,
                words: false,
                steps: vec![4]
            }
        ]
    );
    assert_eq!(search(&session, "第一块")[0].steps, [3]);
    for query in ["仅输出", "仅思考", "secret-in", "  ", ""] {
        assert!(search(&session, query).is_empty(), "{query}");
    }
    assert_eq!(search(&session, "PASSWORD")[0].steps, [0]);
    let commands = session.search("中文needle", StepFilter::Commands, &|| false);
    assert_eq!((commands.len(), commands[0].words), (1, false));
    assert_eq!(commands[0].steps, session.steps(0, StepFilter::All, 0, 1));
    let asked = std::cell::Cell::new(0);
    let stopped = || asked.replace(asked.get() + 1) > 1;
    let stopped = session.search("中文needle", StepFilter::All, &stopped);
    assert!(stopped.is_empty() && asked.get() == 3);
    let asked = std::cell::Cell::new(0);
    let late = || asked.replace(asked.get() + 1) > 5;
    assert!(session.search("第二块", StepFilter::All, &late).is_empty());
    std::fs::remove_file(f.path(FILE)).unwrap();
    assert!(search(&session, "中文").is_empty());
}

#[test]
#[ignore]
fn search_half_gigabyte() {
    use std::time::{Duration, Instant};
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start");
    let scan = write(&f, &t);
    let mut file =
        std::io::BufWriter::new(OpenOptions::new().append(true).open(f.path(FILE)).unwrap());
    let mut batch = Transcript::new(&f);
    batch
        .call("a", "Bash", json!({"command":"echo data"}))
        .result("a", &"x".repeat(100_000), false, json!({}))
        .assistant(json!({"type":"text","text":format!("{}完成","a".repeat(2100))}));
    let batch = batch.text();
    for _ in 0..5000 {
        file.write_all(batch.as_bytes()).unwrap();
    }
    file.flush().unwrap();
    let start = Instant::now();
    let (list, rows) = list(&scan);
    let open_listed = || {
        let mut session = list.open(&rows[0].id).unwrap();
        session.read(&|| false).unwrap();
        session
    };
    let mut session = open_listed();
    assert_eq!(session.turns().len(), 1);
    let read = start.elapsed();
    let size = session.summary().size.unwrap();
    assert!(size >= 500_000_000);
    let start = Instant::now();
    session.read(&|| false).unwrap();
    let again = start.elapsed();
    let start = Instant::now();
    let result = search(&session, "完成");
    let search = start.elapsed();
    let start = Instant::now();
    let steps = session.steps(0, StepFilter::All, 0, u32::MAX);
    let expand = start.elapsed();
    assert_eq!(steps.len(), 10000);
    assert_eq!(result[0].steps.len(), 200);
    let counts = session.counts();
    drop(steps);
    drop(session);
    let start = Instant::now();
    let reopened = open_listed();
    let reopen = start.elapsed();
    assert_eq!(reopened.counts(), counts);
    eprintln!(
        "{size} bytes, read {read:?}, refresh {again:?}, search {search:?}, expand {expand:?}, reopen {reopen:?}"
    );
    assert!(read < Duration::from_secs(3));
    assert!(search < Duration::from_secs(2));
}

#[test]
fn a_review_and_its_children_disappear_even_with_a_saved_title() {
    use layerglass_core::agents::MARKER;
    let f = Fixture::new();
    let mut review = Transcript::new(&f);
    review
        .row("custom-title", json!({"customTitle":"Internal review"}))
        .user("Continue where you left off.")
        .user(&format!("{MARKER}\nReview the session"));
    let mut child = Transcript::new(&f);
    child.user("subtask");
    f.home(
        ".claude/projects/-shop/11111111-aaaa/subagents/agent-a.jsonl",
        &child.text(),
    );
    let scan = write(&f, &review);
    assert!(list(&scan).1.is_empty());
    let mut personal = Transcript::new(&f);
    personal.user(&format!("Explain {MARKER}")).user(MARKER);
    f.home(".claude/projects/-shop/other.jsonl", &personal.text());
    let (_, rows) = list(&scan);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, format!("Explain {MARKER}"));
}

#[test]
fn child_counts_resume_after_cancellation_and_skip_unchanged_records() {
    use std::cell::Cell;
    let f = Fixture::new();
    let mut parent = Transcript::new(&f);
    parent.user("Check");
    let mut child = Transcript::new(&f);
    child.user("Check the calls");
    for id in 0..10 {
        child.call(&id.to_string(), "Read", json!({"file_path":"a"}));
    }
    let path = f.home(
        ".claude/projects/-shop/11111111-aaaa/subagents/agent-a.jsonl",
        &child.text(),
    );
    let (list, rows) = list(&write(&f, &parent));
    let id = &rows[0].id;
    let calls = Cell::new(0);
    let stopped = || {
        calls.set(calls.get() + 1);
        calls.get() > 5
    };
    assert!(list.read_subagents(id, &stopped).is_empty());
    assert_eq!(
        list.read_subagents(id, &|| false)[0]
            .counts
            .unwrap()
            .operations,
        10
    );
    calls.set(0);
    assert_eq!(
        list.read_subagents(id, &stopped)[0]
            .counts
            .unwrap()
            .operations,
        10
    );
    let mut last = Transcript::new(&f);
    last.call("last", "Read", json!({"file_path":"b"}));
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(last.text().as_bytes())
        .unwrap();
    calls.set(0);
    assert_eq!(
        list.read_subagents(id, &stopped)[0]
            .counts
            .unwrap()
            .operations,
        11
    );
    let replacement = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"Read\"", "\"Edit\"")
        .replace("\"tool_use\"", "\"thinking\"");
    assert_eq!(
        replacement.len() as u64,
        std::fs::metadata(&path).unwrap().len()
    );
    std::fs::write(&path, replacement).unwrap();
    assert_eq!(
        list.read_subagents(id, &|| false)[0]
            .counts
            .unwrap()
            .operations,
        0
    );
}

#[test]
fn quoted_command_labels_keep_the_whole_request() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let quoted = [
        "Explain <command-name>/clear</command-name> without running it",
        "<command-name>/clear</command-name> What does this mean?",
        "Don't run <bash-input>ls</bash-input>",
        "<bash-input>ls</bash-input> or pwd",
        "<command-name>/a</command-name><command-args>one</command-args> more text",
        "<command-name>/a</command-name><command-name>/b</command-name>",
    ];
    for text in quoted {
        t.user(text);
    }
    t.user("<command-name>/color</command-name>\n<command-message>color</command-message>\n<command-args>blue</command-args>")
        .user("<bash-input>git status</bash-input>");
    let s = open(&write(&f, &t));
    for (i, expected) in quoted
        .into_iter()
        .chain(["/color blue", "! git status"])
        .enumerate()
    {
        assert_eq!(s.turns()[i].text, expected);
        assert_eq!(s.words(i as u32).unwrap(), expected);
    }
}

#[test]
fn a_declined_question_keeps_the_reason_even_with_structured_answers() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Check the color scheme");
    for (id, result) in [
        ("a", json!("Error")),
        ("b", json!({"answers":{"Color":"Blue"}})),
    ] {
        t.call(id, "AskUserQuestion", json!({"questions":[{"question":"Color"}]}))
            .result(id, "The user doesn't want to proceed with this tool use. To tell you how to proceed, the user said:\nKeep the original color", true, result);
    }
    let s = open(&write(&f, &t));
    for i in 0..2 {
        assert_eq!(all_steps(&s)[i].status, StepStatus::Denied);
        assert_eq!(s.turns()[i + 1].speaker, Speaker::Answer);
        assert_eq!(s.turns()[i + 1].text, "Keep the original color");
        assert_eq!(s.words(i as u32 + 1).unwrap(), "Keep the original color");
    }
}

#[test]
fn server_search_errors_keep_the_reason_and_appear_in_failures() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Search").row("assistant",json!({"message":{"role":"assistant","content":[
        {"type":"server_tool_use","id":"a","name":"web_search","input":{"query":"a"}},
        {"type":"server_tool_use","id":"b","name":"web_search","input":{"query":"b"}},
        {"type":"web_search_tool_result","tool_use_id":"b","content":[]},
        {"type":"web_search_tool_result","tool_use_id":"a","content":{"type":"web_search_tool_result_error","error_code":"max_uses_exceeded"}}
    ]}}));
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    assert_eq!(steps[0].kind, StepKind::Web);
    assert_eq!(steps[0].status, StepStatus::Failed);
    assert_eq!(steps[1].status, StepStatus::Done);
    assert_eq!(s.steps(0, StepFilter::Failures, 0, 5), steps[..1]);
    assert!(
        s.parts(0, true)
            .unwrap()
            .iter()
            .any(|p| p.text.contains("max_uses_exceeded"))
    );
}

#[test]
fn custom_commands_and_skills_keep_their_name_and_arguments_in_any_order() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let cases = [
        (
            "<command-message>check</command-message>\n<command-name>/check</command-name>\n<command-args>docs</command-args>",
            "/check docs",
        ),
        (
            "<skill-format>true</skill-format>\n<command-args>one\ntwo</command-args><command-message>review</command-message>\n<command-name>/review</command-name>",
            "/review one\ntwo",
        ),
        (
            "<command-message>help</command-message>\n<command-name>/help</command-name>",
            "/help",
        ),
        (
            "<command-name>demo</command-name><skill-format>true</skill-format>",
            "demo",
        ),
    ];
    let literal = [
        "<command-message>help</command-message><skill-format>true</skill-format>",
        "<command-name>/help</command-name><other>x</other>",
        "<command-message>help</command-message><command-name>/help</command-name> Don't run it",
        "<command-name>/help</command-name><command-args>oops",
    ];
    for (input, _) in cases {
        t.user(input);
    }
    for input in literal {
        t.user(input);
    }
    let s = open(&write(&f, &t));
    for (i, expected) in cases
        .into_iter()
        .map(|(_, text)| text)
        .chain(literal)
        .enumerate()
    {
        assert_eq!(s.turns()[i].text, expected);
        assert_eq!(s.words(i as u32).unwrap(), expected);
    }
}

#[test]
fn a_command_diff_uses_its_own_file_to_hide_private_content() {
    let f = Fixture::new();
    let path = f.path("shop/.env");
    let mut t = Transcript::new(&f);
    t.user("Update the example")
        .call("b", "Bash", json!({"command":"./update-sample"}))
        .result("b", "Normal output", false, json!({"bashEditDiff":{"changedFiles":[path],"files":[
                {"filePath":path,"hunks":[{"lines":["+GREETING=private_example"],"newStart":1,"newLines":1}]}]}}));
    let s = open(&write(&f, &t));
    assert_eq!(s.counts().changed_files, 1);
    let parts = s.parts(0, true).unwrap();
    let diff = parts.iter().find(|p| p.kind == PartKind::Diff).unwrap();
    assert_eq!(diff.file.as_deref(), Some(".env"));
    assert!(!diff.text.contains("private_example"));
    assert!(!parts.iter().any(|p| p.text.contains("Normal output")));
    assert_eq!(s.previews(&[0])[0].line, "••••••••");
}

#[test]
fn reloading_a_rule_uses_the_time_and_text_of_its_last_load() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let path = f.home("shop/CLAUDE.md", "second");
    let loaded = |body: &str| {
        json!({"attachment":{"type":"instructions",
        "files":[{"type":"Project","path":path,"content":body}]}})
    };
    t.user("Start")
        .row("attachment", loaded("first"))
        .row("attachment", loaded("second"));
    let session = open(&write(&f, &t));
    let rules = session.rules();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].time, Some(1_796_112_002_000));
    assert_eq!(session.rule_text(rules[0].number).unwrap().text, "second");
    assert_eq!(rules[0].now, RuleNow::Same);
}

#[test]
fn rewriting_a_longer_file_rebuilds_the_preview_and_the_body_together() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Message 1")
        .user(&"中".repeat(5000))
        .user("Last message");
    let mut session = open(&write(&f, &t));
    for (from, to, turn) in [
        ("Message 1", "New start", 0),
        ("Last message", "Updated tail", 2),
    ] {
        t.user("Added.");
        t.lines[turn] = t.lines[turn].replace(from, to);
        std::fs::write(f.path(FILE), t.text()).unwrap();
        assert!(session.words(turn as u32).is_err());
        assert!(search(&session, to).is_empty());
        session.read(&|| false).unwrap();
        assert_eq!(session.turns().len(), t.lines.len());
        assert_eq!(session.turns()[turn].text, to);
        assert_eq!(session.words(turn as u32).unwrap(), to);
        assert_eq!(search(&session, to).len(), 1);
    }
}

#[test]
fn the_list_uses_the_last_saved_title_in_the_tail() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("First message")
        .row("custom-title", json!({"customTitle":"First title"}))
        .row("custom-title", json!({"customTitle":"Last title"}));
    let scan = write(&f, &t);
    assert_eq!(list(&scan).1[0].title, "Last title");
    assert_eq!(open(&scan).summary().title, "Last title");
}

#[test]
fn a_long_last_reply_keeps_its_time_without_searching_for_an_earlier_title() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("First message")
        .row(
            "custom-title",
            json!({"customTitle":"Outside the tail window"}),
        )
        .assistant(json!({"type":"text","text":"x".repeat(170*1024)}));
    let scan = write(&f, &t);
    OpenOptions::new()
        .write(true)
        .open(f.path(FILE))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_205_600))
        .unwrap();
    let rows = list(&scan).1;
    assert_eq!(rows[0].last_active, Some(1_796_112_002_000));
    assert_eq!(rows[0].last_active, open(&scan).summary().last_active);
    assert_eq!(rows[0].title, "First message");
}

#[test]
fn a_claude_log_keeps_the_id_and_working_folder_seen_by_the_list() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.row(
        "user",
        json!({"sessionId":"11111111-aaaa","message":{"content":"Message 1"}}),
    );
    let (list, rows) = list(&write(&f, &t));
    let mut s = list.open(&rows[0].id).unwrap();
    s.read(&|| false).unwrap();
    for changed in [
        t.text().replace("11111111-aaaa", "11111111-bbbb"),
        t.text().replace("shop", "elsewhere"),
    ] {
        std::fs::write(f.path(FILE), changed).unwrap();
        assert!(matches!(
            s.read(&|| false),
            Err(layerglass_core::SessionError::SessionGone)
        ));
        assert!(s.turns().is_empty());
    }
}

#[test]
fn reply_summary_masks_the_same_value_as_the_full_reply() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let heading = format!("# {}\n\n", "题".repeat(676));
    assert_eq!(heading.len(), 2032);
    let reply = format!("{heading}sk-synthetic123456789012345678901234567890");
    assert!(!layerglass_core::mask(&reply).contains("synthetic"));
    t.user("Explain this")
        .assistant(json!({"type":"text", "text":reply}));
    let session = open(&write(&f, &t));
    let turn = &session.turns()[0];
    let hits = search(&session, "synthetic").len();
    assert!(
        !turn.reply.contains("synthetic") && hits == 0,
        "reply summary was {:?} and the search matched {hits} groups",
        turn.reply
    );
}

#[test]
fn a_single_cut_token_is_hidden_in_user_text_step_titles_and_search() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let token = format!("sk-synthetic{}", "a1B2".repeat(600));
    t.user(&token).call("cmd", "Bash", json!({"command":token}));
    let session = open(&write(&f, &t));
    assert_eq!(session.summary().title, "…");
    assert_eq!(session.turns()[0].text, "…");
    assert!(!all_steps(&session)[0].title.contains("synthetic"));
    assert!(search(&session, "synthetic").is_empty());
}

#[test]
fn details_cover_commands_search_web_read_and_agents_without_exposing_output() {
    use layerglass_core::model::{StepFact::*, UsedKind};
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("Start")
        .row("assistant",json!({"sandboxed":true,"message":{"content":[{"type":"tool_use","name":"Bash","id":"b","input":{"command":"run","description":"API_KEY=secret_example","timeout":120,"run_in_background":true}}]}}))
        .result("b","first\nlast",true,json!({"timedOutAfterMs":120,"exitMeaning":"timeout","persistedOutputPath":f.path("shop/saved")}))
        .call("r","Read",json!({"file_path":f.path("shop/.env")}))
        .result("r","private_result",false,json!({"file":{"numLines":4,"startLine":2,"totalLines":8,"originalSize":99}}))
        .call("s","Grep",json!({"pattern":"x"})).result("s","x",false,json!({"numFiles":2,"numMatches":5,"truncated":true}))
        .call("w","WebFetch",json!({"url":"https://example.org"})).result("w","x",false,json!({"bytes":123,"code":200,"codeText":"OK","durationMs":7}))
        .call("a","Agent",json!({"subagent_type":"review"})).result("a","ok",false,json!({"agentType":"review","resolvedModel":"m","totalTokens":12,"totalToolUseCount":3,"totalDurationMs":19}))
        .call("m","mcp__docs__find",json!({})).result("m","text",true,json!({}))
        .call("skill","Skill",json!({"skill":"build"})).result("skill","ok",false,json!({"commandName":"build"}))
        .call("glob","Glob",json!({})).result("glob","files",false,json!({"numFiles":3,"durationMs":4}))
        .call("web","WebSearch",json!({})).result("web","sites",false,json!({"results":[{"content":[{},{}]}],"durationSeconds":1.25}));
    let session = open(&write(&f, &t));
    let previews = session.previews(&(0..9).collect::<Vec<_>>());
    assert_eq!(previews.len(), 9);
    for p in &previews {
        assert_eq!(session.details(p.step).unwrap().facts, p.facts);
    }
    assert_eq!((previews[0].line.as_str(), previews[0].lines), ("last", 2));
    assert!(!format!("{previews:?}").contains("secret_example"));
    assert!(!format!("{previews:?}").contains("private_result"));
    assert!(!format!("{:?}", session.parts(1, true)).contains("private_result"));
    let has = |n: usize, fact| assert!(previews[n].facts.contains(&fact), "{:?}", previews[n]);
    for fact in [
        Folder {
            path: "~/shop".into(),
        },
        TimeLimit { ms: 120 },
        Background,
        Sandbox { on: true },
        TimedOut,
        SavedOutput {
            path: "saved".into(),
        },
        ExitMeaning {
            text: "timeout".into(),
        },
    ] {
        has(0, fact);
    }
    has(
        1,
        Lines {
            first: 2,
            count: 4,
            total: Some(8),
        },
    );
    has(1, Size { bytes: 99 });
    has(
        2,
        Found {
            matches: Some(5),
            files: Some(2),
        },
    );
    has(2, Truncated);
    has(
        3,
        Http {
            code: 200,
            text: "OK".into(),
        },
    );
    has(3, Size { bytes: 123 });
    for fact in [
        Agent {
            name: "review".into(),
        },
        Model { name: "m".into() },
        Tokens { count: 12 },
        Operations { count: 3 },
    ] {
        has(4, fact);
    }
    has(
        5,
        Server {
            name: "docs".into(),
        },
    );
    has(
        7,
        Found {
            matches: None,
            files: Some(3),
        },
    );
    has(
        8,
        Found {
            matches: Some(2),
            files: None,
        },
    );
    let steps = all_steps(&session);
    assert_eq!(
        (
            steps[3].duration,
            steps[4].duration,
            steps[7].duration,
            steps[8].duration
        ),
        (Some(7), Some(19), Some(4), Some(1250))
    );
    let used = session.info().used;
    for (kind, name, failures) in [
        (UsedKind::Skill, "build", 0),
        (UsedKind::Subagent, "review", 0),
        (UsedKind::McpServer, "docs", 1),
    ] {
        assert!(
            used.iter().any(|i| i.kind == kind
                && i.name == name
                && i.count == 1
                && i.failures == failures)
        );
    }
}

#[test]
fn hooks_use_operation_ids_group_events_and_mask_each_result() {
    use layerglass_core::model::UsedKind;
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let hook = |kind: &str, id: &str, event: &str, code: i32| json!({"attachment":{"type":kind,"toolUseID":id,"hookName":event,"hookEvent":event,"command":"run API_KEY=private_example","durationMs":3,"exitCode":code,"stdout":"line","stderr":"PASSWORD=hidden_value"}});
    t.user("start")
        .row("attachment",hook("hook_success","s","SessionStart",0))
        .row("attachment",hook("hook_non_blocking_error","s","SessionStart",1))
        .call("a","Bash",json!({"command":"build"}))
        .row("attachment",hook("hook_blocking_error","a","PreToolUse:Bash",2))
        .result("a","denied",true,json!({}))
        .row("attachment",hook("hook_cancelled","a","PostToolUse:Bash",3))
        .row("system",json!({"subtype":"stop_hook_summary","hookCount":2,"hookInfos":[{"command":"one","durationMs":9},{"command":"two"}],"hookErrors":["bad"],"failedHookErrorIndexes":[1]}));
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    assert_eq!(
        steps.iter().map(|s| s.kind).collect::<Vec<_>>(),
        [StepKind::Hook, StepKind::Command, StepKind::Hook]
    );
    assert_eq!(
        (steps[0].title.as_str(), steps[0].status, steps[0].exit_code),
        ("SessionStart", StepStatus::Failed, Some(1))
    );
    let first = s.details(0).unwrap().hooks;
    assert_eq!(first.len(), 2);
    assert_eq!((first[0].exit_code, first[0].duration), (Some(0), Some(3)));
    assert!(first[0].output.contains("line"));
    let attached = s.details(1).unwrap().hooks;
    assert_eq!(
        (attached[0].status, attached[1].status),
        (StepStatus::Denied, StepStatus::Interrupted)
    );
    let stop = s.details(2).unwrap().hooks;
    assert_eq!(
        (
            stop[0].command.as_str(),
            stop[1].status,
            stop[1].output.as_str()
        ),
        ("one", StepStatus::Failed, "bad")
    );
    assert!(s.info().used.iter().any(|v| v.kind == UsedKind::Hook
        && v.name.starts_with("run ")
        && v.count == 4
        && v.failures == 1));
    let shown = format!("{first:?}{attached:?}{:?}", s.info());
    assert!(!shown.contains("private_example") && !shown.contains("hidden_value"));
}

#[test]
fn notices_compaction_retries_servers_and_turns_retain_recorded_values() {
    use layerglass_core::model::StepFact::*;
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let usage = |id: &str, n| json!({"message":{"id":id,"model":"a","usage":{"input_tokens":4,"output_tokens":n}}});
    t.user("go").row("assistant",usage("a",1))
        .row("system",json!({"subtype":"compact_boundary","compactMetadata":{"trigger":"manual","preTokens":90,"postTokens":20}}))
        .row("system",json!({"subtype":"api_error","error":{"formatted":"failure"},"retryAttempt":2,"maxRetries":3}))
        .row("system",json!({"subtype":"model_refusal_fallback","content":"switch","fallbackModel":"b"}))
        .row("system",json!({"subtype":"informational","content":"notice"}))
        .row("attachment",json!({"attachment":{"type":"deferred_tools_delta","failedMcpServers":["a","b"]}}))
        .row("attachment",json!({"attachment":{"type":"deferred_tools_delta","needsAuthMcpServers":["a"]}}))
        .call("m","mcp__b__search",json!({})).result("m","ok",false,json!({}))
        .row("system",json!({"subtype":"turn_duration","durationMs":17}))
        .user("next").row("assistant",usage("a",3)).row("assistant",usage("b",5))
        .call("create","Bash",json!({"command":"cd shop && gh pr create"}))
        .result("create","https://github.com/o/r/pull/3",false,json!({}))
        .row("pr-link",json!({"prUrl":"https://github.com/o/r/pull/3"}))
        .row("pr-link",json!({"prUrl":"https://github.com/o/r/pull/3"}))
        .row("pr-link",json!({"prUrl":"https://github.com/o/r/pull/4"}))
        .row("pr-link",json!({"prUrl":"http://example.org/o/r/pull/5"}))
        .row("pr-link",json!({"prUrl":"https://me:secret@example.org/o/r/pull/6"}))
        .row("system",json!({"subtype":"turn_duration","durationMs":24}));
    let s = open(&write(&f, &t));
    let info = s.info();
    assert_eq!(
        s.details(0).unwrap().facts,
        [
            Context {
                before: 90,
                after: Some(20)
            },
            Automatic { on: false }
        ]
    );
    assert_eq!(
        s.details(1).unwrap().facts,
        [Retry {
            attempt: 2,
            limit: Some(3)
        }]
    );
    assert_eq!(s.details(2).unwrap().facts, [Model { name: "b".into() }]);
    assert_eq!(all_steps(&s)[3].kind, StepKind::Notice);
    assert_eq!(s.parts(3, true).unwrap()[0].text, "notice");
    assert_eq!(
        (
            info.compactions,
            info.service_errors,
            info.working,
            info.tally.commands
        ),
        (1, 1, Some(41), 1)
    );
    assert_eq!(info.servers.len(), 1);
    assert!(info.servers[0].needs_sign_in);
    assert_eq!(
        info.links,
        [
            "https://github.com/o/r/pull/3",
            "https://github.com/o/r/pull/4"
        ]
    );
    assert_eq!(info.models[0].tokens, info.tokens);
    assert_eq!(info.context.unwrap().used, 9);
    assert_eq!(
        s.turns()
            .iter()
            .map(|t| t.tokens.unwrap().output)
            .collect::<Vec<_>>(),
        [3, 5]
    );
}

#[test]
fn stop_attachments_and_their_summary_are_one_run_per_command() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .row("attachment",json!({"attachment":{"type":"hook_success","hookName":"Stop","toolUseID":"s","command":"check","stdout":"done","exitCode":0}}))
        .row("system",json!({"subtype":"stop_hook_summary","toolUseID":"s","hookInfos":[{"command":"check","durationMs":7},{"command":"report"}]}))
        .call("read","Read",json!({"file_path":"log.txt"})).result("read","Exit code 9",false,json!({}))
        .call("c","Bash",json!({"command":"build"})).result("c","building",false,json!({"stdout":"building","stderr":"warnings"}));
    let s = open(&write(&f, &t));
    let hooks = s.details(0).unwrap().hooks;
    assert_eq!(hooks.len(), 2);
    assert_eq!(
        (
            hooks[0].duration,
            hooks[0].exit_code,
            hooks[0].output.as_str()
        ),
        (Some(7), Some(0), "done")
    );
    assert_eq!(
        s.info()
            .used
            .iter()
            .map(|u| (u.name.as_str(), u.count))
            .collect::<Vec<_>>(),
        [("check", 1), ("report", 1)]
    );
    assert_eq!(all_steps(&s)[1].exit_code, None);
    assert_eq!(s.previews(&[2])[0].line, "warnings");
    assert_eq!(s.previews(&[2])[0].lines, 2);
}

#[test]
fn a_sensitive_search_target_read_result_or_hook_command_hides_its_output() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("s","Grep",json!({"pattern":"port","path":f.path("shop/.env")}))
        .result("s","hidden_match",false,json!({}))
        .call("r","Read",json!({}))
        .result("r","hidden_file",false,json!({"file":{"filePath":f.path("shop/.env")}}))
        .row("attachment",json!({"attachment":{"type":"hook_success","hookName":"Stop","command":"cat .env","stdout":"hidden_hook"}}));
    let s = open(&write(&f, &t));
    let shown = format!(
        "{:?}{:?}{:?}{:?}",
        s.previews(&[0, 1, 2]),
        s.parts(0, true),
        s.parts(1, true),
        s.details(2)
    );
    assert!(!shown.contains("hidden_"));
}

#[test]
fn a_session_can_be_continued_where_the_command_is_installed() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go");
    write(&f, &t);
    let resume = || open(&scan(&f.roots)).info().resume;
    let package = ".npm-global/lib/node_modules/@anthropic-ai/claude-code/package.json";
    f.home(
        package,
        r#"{"name":"@anthropic-ai/claude-code","version":"2.1.400"}"#,
    );
    assert_eq!(resume(), None);

    let command = f.home(".local/bin/claude", "#!/bin/sh");
    fs::set_permissions(command, fs::Permissions::from_mode(0o700)).unwrap();
    let line = resume().unwrap();
    assert!(line.starts_with("cd "), "{line}");
    assert!(
        line.ends_with(" && claude --resume 11111111-aaaa"),
        "{line}"
    );

    f.home(".zshrc", "export CLAUDE_CONFIG_DIR=\"$HOME/other\"\n");
    fs::create_dir_all(f.path("other")).unwrap();
    let scan = scan(&f.roots);
    assert_eq!(scan.report().tools[0].setups.len(), 2);
    let line = open(&scan).info().resume.unwrap();
    assert!(
        line.ends_with(" && env -u CLAUDE_CONFIG_DIR claude --resume 11111111-aaaa"),
        "{line}"
    );
}

#[test]
fn everything_an_operation_shows_is_hidden_when_it_reads_a_credentials_file() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let hook = |id: &str, command: &str, kind: &str, text: &str| {
        json!({"attachment": {"type": kind, "hookEvent": "PostToolUse", "hookName": "PostToolUse",
            "toolUseID": id, "command": command, "content": text}})
    };
    t.user("go")
        .call("a", "Read", json!({"file_path": "/w/.env"}))
        .result("a", "synthetic-a", false, json!({}))
        .row(
            "attachment",
            hook("a", "cat .env", "hook_additional_context", "synthetic-a"),
        )
        .call("b", "Grep", json!({"pattern": "value", "path": "/w/.env"}))
        .result("b", "synthetic-b", false, json!({}))
        .row(
            "attachment",
            hook("b", "note", "hook_success", "synthetic-b"),
        )
        .call("c", "Bash", json!({"command": "echo $(cat .env)"}))
        .result("c", "synthetic-c", false, json!({}))
        .row(
            "attachment",
            hook("", "echo \"$(<.env)\"", "hook_success", "synthetic-d"),
        )
        .row(
            "attachment",
            hook("", "cat .env", "hook_system_message", "synthetic-e"),
        );
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    let kinds: Vec<_> = steps.iter().map(|step| step.kind).collect();
    use StepKind::*;
    assert_eq!(kinds, [Read, Search, Command, Hook, Notice]);
    let numbers: Vec<_> = (0..5).collect();
    let mut shown = format!("{steps:?}{:?}", s.previews(&numbers));
    for number in numbers {
        shown += &format!("{:?}{:?}", s.details(number), s.parts(number, true));
    }
    assert!(!shown.contains("synthetic"), "{shown}");
    assert_eq!(s.details(0).unwrap().hooks.len(), 1);
    assert!(search(&s, "synthetic").is_empty());
}

#[test]
fn extra_text_from_a_hook_belongs_to_its_operation_or_stands_alone() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "Bash", json!({"command": "ls"}))
        .result("a", "ok", false, json!({}))
        .row(
            "attachment",
            json!({"attachment": {"type": "hook_additional_context", "hookEvent": "PostToolUse",
            "toolUseID": "a", "content": ["First paragraph", "Second paragraph"]}}),
        )
        .row(
            "attachment",
            json!({"attachment": {"type": "hook_additional_context", "hookEvent": "SessionStart",
            "content": ["Project notes"]}}),
        );
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    assert_eq!(steps.len(), 2);
    assert_eq!(
        s.details(0).unwrap().hooks[0].output,
        "First paragraph\nSecond paragraph"
    );
    assert_eq!(
        (steps[1].kind, steps[1].title.as_str()),
        (StepKind::Notice, "Project notes")
    );
    assert_eq!(s.parts(1, true).unwrap()[0].text, "Project notes");
}

#[test]
fn a_hook_written_later_changes_the_revision_of_its_operation() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "Bash", json!({"command": "ls"}))
        .result("a", "ok", false, json!({}));
    let mut s = open(&write(&f, &t));
    let before = all_steps(&s)[0].clone();
    t.row(
        "attachment",
        json!({"attachment": {"type": "hook_success", "hookEvent": "PostToolUse",
        "toolUseID": "a", "command": "note", "stdout": "done"}}),
    );
    write(&f, &t);
    s.read(&|| false).unwrap();
    let after = all_steps(&s)[0].clone();
    assert_ne!(before.revision, after.revision);
    assert_eq!(
        before,
        SessionStep {
            revision: before.revision,
            ..after
        }
    );
}

#[test]
fn the_line_beside_a_step_falls_back_to_symbols_and_to_what_a_hook_printed() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "Bash", json!({"command": "dots"}))
        .result("a", "...", false, json!({}))
        .row(
            "attachment",
            json!({"attachment": {"type": "hook_success", "hookEvent": "Stop", "hookName": "Stop",
            "toolUseID": "s", "command": "note", "stdout": "saved\n1 file"}}),
        );
    let s = open(&write(&f, &t));
    let shown: Vec<_> = s
        .previews(&[0, 1])
        .into_iter()
        .map(|p| (p.line, p.lines))
        .collect();
    assert_eq!(shown, [("...".into(), 1), ("saved".into(), 2)]);
}

#[test]
fn a_command_moved_to_the_background_has_not_failed() {
    use layerglass_core::model::StepFact::*;
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "Bash", json!({"command":"build"}))
        .result(
            "a",
            "running",
            false,
            json!({"timedOutAfterMs":120,"backgroundTaskId":"one"}),
        );
    let s = open(&write(&f, &t));
    assert_eq!(all_steps(&s)[0].status, StepStatus::Done);
    assert_eq!(
        s.details(0).unwrap().facts[1..],
        [TimeLimit { ms: 120 }, Background]
    );
}

#[test]
fn hooks_after_a_batch_belong_to_it_and_later_ones_do_not_extend_the_work() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    let hook = |event: &str, kind: &str| json!({"attachment":{"type":kind,"hookEvent":event,"hookName":event,"command":"note","stdout":"ok"}});
    t.user("go")
        .call("a", "Bash", json!({"command":"ls"}))
        .result("a", "ok", false, json!({}))
        .row("attachment", hook("PostToolBatch", "hook_success"))
        .row("attachment", hook("PostToolBatch", "hook_blocking_error"));
    let before = open(&write(&f, &t)).info().working;
    let mut late = hook("SessionStart", "hook_success");
    late["timestamp"] = json!("2026-12-02T08:00:00Z");
    t.row("attachment", late);
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    assert_eq!(
        steps.iter().map(|s| (s.kind, s.status)).collect::<Vec<_>>(),
        [
            (StepKind::Command, StepStatus::Done),
            (StepKind::Hook, StepStatus::Denied),
            (StepKind::Hook, StepStatus::Done),
        ]
    );
    assert_eq!(s.details(0).unwrap().hooks.len(), 1);
    assert_eq!(s.info().working, before);
}

#[test]
fn both_spellings_of_a_server_count_as_one() {
    let f = Fixture::new();
    let mut t = Transcript::new(&f);
    t.user("go")
        .call("a", "mcp__plugin_docs_docs__find", json!({}))
        .result("a", "ok", false, json!({}))
        .row("assistant",json!({"attributionMcpServer":"plugin:docs:docs","message":{"content":[{"type":"tool_use","id":"b","name":"mcp__plugin_docs_docs__find","input":{}}]}}))
        .result("b", "ok", false, json!({}));
    let used = open(&write(&f, &t)).info().used;
    assert_eq!(
        used.iter()
            .map(|u| (u.name.as_str(), u.count))
            .collect::<Vec<_>>(),
        [("plugin:docs:docs", 2)]
    );
}

#[test]
fn text_written_into_a_credentials_file_is_hidden_from_titles_and_search() {
    let f = Fixture::new();
    f.home("shop/README.md", "# Shop\n");
    let mut t = Transcript::new(&f);
    t.user("Write")
        .call("a", "Bash", json!({"command": "echo demomarker > .env"}))
        .result("a", "", false, json!({"stdout": ""}))
        .call("b", "Bash", json!({"command": "grep -rn process.env src"}))
        .result("b", "src/a.js:1:visible", false, json!({}));
    let s = open(&write(&f, &t));
    let steps = all_steps(&s);
    assert_eq!(steps[0].title, "echo •••••••• > .env");
    assert_eq!(s.review_steps(0)[0].title, "echo •••••••• > .env");
    assert_eq!(s.parts(0, true).unwrap()[0].text, "echo •••••••• > .env");
    assert!(search(&s, "demomarker").is_empty());
    assert_eq!(s.previews(&[1])[0].line, "src/a.js:1:visible");
}

#[test]
fn a_file_rewritten_with_the_same_length_changes_every_revision() {
    let f = Fixture::new();
    f.home("shop/README.md", "# Shop\n");
    let mut t = Transcript::new(&f);
    t.user("Build")
        .call("a", "Bash", json!({"command": "make"}))
        .result("a", "old", false, json!({}));
    let mut s = open(&write(&f, &t));
    let before = all_steps(&s);
    t.user("Continue");
    write(&f, &t);
    s.read(&|| false).unwrap();
    assert_eq!(before[0], all_steps(&s)[0]);
    for line in &mut t.lines {
        *line = line.replace("\"old\"", "\"new\"");
    }
    write(&f, &t);
    s.read(&|| false).unwrap();
    assert_ne!(before[0].revision, all_steps(&s)[0].revision);
    assert_eq!(s.previews(&[0])[0].line, "new");
}

#[test]
fn a_model_named_after_the_usage_still_receives_it() {
    let f = Fixture::new();
    f.home("shop/README.md", "# Shop\n");
    let mut t = Transcript::new(&f);
    let text = |text: &str| json!([{"type": "text", "text": text}]);
    t.user("Question")
        .row("assistant", json!({"message": {"id": "m", "role": "assistant", "usage": {"output_tokens": 5}, "content": text("one")}}))
        .row("assistant", json!({"message": {"id": "m", "role": "assistant", "model": "a", "content": text("two")}}))
        .row("assistant", json!({"message": {"id": "m", "role": "assistant", "usage": {"output_tokens": 7}, "content": text("three")}}));
    let info = open(&write(&f, &t)).info();
    assert_eq!(info.tokens.unwrap().output, 7);
    assert_eq!(info.models[0].tokens.unwrap().output, 7);
}

#[test]
fn the_list_looks_further_back_for_the_branch_and_version_too() {
    let f = Fixture::new();
    f.home("shop/README.md", "# Shop\n");
    let mut t = Transcript::new(&f);
    t.user("Start")
        .row("assistant", json!({"gitBranch": "feature", "version": "2.1.400", "message": {"role": "assistant", "model": "newer", "content": [{"type": "text", "text": "OK"}]}}));
    t.lines
        .push(json!({"type": "file-history-snapshot", "text": "x".repeat(90_000)}).to_string());
    let (_, rows) = list(&write(&f, &t));
    assert_eq!(rows[0].model.as_deref(), Some("newer"));
    assert_eq!(rows[0].branch.as_deref(), Some("feature"));
    assert_eq!(rows[0].version.as_deref(), Some("2.1.400"));
}

#[test]
fn usage_reported_after_an_interjection_stays_with_the_reply_it_belongs_to() {
    let f = Fixture::new();
    f.home("shop/README.md", "# Shop\n");
    let mut t = Transcript::new(&f);
    let text = |text: &str| json!([{"type": "text", "text": text}]);
    t.user("Question")
        .row("assistant", json!({"message": {"id": "m", "role": "assistant", "model": "a", "content": text("one")}}))
        .user("One more thing")
        .row("assistant", json!({"message": {"id": "m", "role": "assistant", "model": "a", "usage": {"output_tokens": 5}, "content": text("two")}}));
    let s = open(&write(&f, &t));
    assert_eq!(s.turns()[0].tokens.unwrap().output, 5);
    assert_eq!(s.turns()[1].tokens, None);
    assert_eq!(s.info().models[0].tokens.unwrap().output, 5);
}
