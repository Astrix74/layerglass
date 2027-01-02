#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::copies::Copies;
use crate::fixtures::Fixture;
use crate::matches::search;
use crate::timeline::{self, lines, open, steps};
use layerglass_core::model::{Speaker, StepKind, StepStatus};
use rusqlite::{Connection, params};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};
use serde_json::{Value, json};
use std::sync::Arc;

fn db(f: &Fixture, agent: &str) -> Connection {
    f.home(".openclaw/openclaw.json", "{}");
    let path = f.home(
        &format!(".openclaw/agents/{agent}/agent/openclaw-agent.sqlite"),
        "",
    );
    let db = Connection::open(path).unwrap();
    db.execute_batch("
        CREATE TABLE session_nodes(session_key TEXT,current_session_id TEXT,label TEXT,display_name TEXT,spawned_by TEXT,entry_json TEXT,created_via TEXT,updated_at INTEGER);
        CREATE TABLE session_windows(session_id TEXT,session_key TEXT,updated_at INTEGER,transcript_updated_at INTEGER,display_name TEXT,channel TEXT,reason TEXT,spawned_by TEXT);
        CREATE TABLE session_transcript_index_state(session_id TEXT, updated_at INTEGER);
        CREATE TABLE transcript_events(session_id TEXT,seq INTEGER,event_json TEXT,event_zstd BLOB,event_utf8_bytes INTEGER,PRIMARY KEY(session_id,seq));
        CREATE TABLE session_transcript_active_events(session_id TEXT,event_seq INTEGER,active_position INTEGER);
    ").unwrap();
    db
}

fn window(f: &Fixture, db: &Connection, id: &str, parent: Option<&str>) {
    let key = format!("agent:{id}");
    db.execute(
        "INSERT INTO session_nodes VALUES(?1,?2,'Sample',NULL,NULL,?3,'channel',5)",
        params![
            key,
            id,
            json!({"spawnedBySessionId": parent,"thinkingLevel":"low","elevatedLevel":"ask"})
                .to_string()
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO session_windows VALUES(?1,?2,8,9,NULL,'chat','initial',NULL)",
        params![id, key],
    )
    .unwrap();
    db.execute(
        "INSERT INTO session_transcript_index_state VALUES(?1,9)",
        [id],
    )
    .unwrap();
    event(
        db,
        id,
        0,
        json!({"type":"session","id":id,"cwd":f.path("demo"),"timestamp":"2026-12-01T08:00:00Z"}),
    );
}

fn event(db: &Connection, id: &str, seq: i64, value: Value) {
    db.execute(
        "INSERT INTO transcript_events VALUES(?1,?2,?3,NULL,NULL)",
        params![id, seq, lines(&[value])],
    )
    .unwrap();
    db.execute(
        "INSERT INTO session_transcript_active_events VALUES(?1,?2,?2)",
        params![id, seq],
    )
    .unwrap();
}

fn user(value: &str, origin: &str) -> Value {
    json!({"type":"message","message":{"role":"user","provenance":{"kind":origin},"content":value}})
}

fn result(id: &str, tool: &str, details: Value) -> Value {
    json!({"type":"message","message":{"role":"toolResult","toolCallId":id,"toolName":tool,"details":details,"content":[{"type":"text","text":"Result"}]}})
}

#[test]
fn active_branch_provenance_usage_and_child_in_another_agent_database() {
    let f = Fixture::new();
    let parent = db(&f, "p");
    window(&f, &parent, "main", None);
    window(&f, &parent, "skipped", None);
    event(
        &parent,
        "skipped",
        1,
        user(layerglass_core::agents::MARKER, "external_user"),
    );
    let child = db(&f, "worker");
    window(&f, &child, "child", Some("main"));
    event(&child, "child", 1, user("Task", "inter_session"));
    for (n,value) in [
        user("Request","external_user"),
        json!({"type":"message","message":{"role":"assistant","responseId":"r","model":"a","usage":{"input":10,"cacheRead":1,"cacheWrite":2,"output":4,"cost":{"total":0.01}},"content":[
            {"type":"thinking","thinking":"Reasoning"},{"type":"text","text":"Reply"},
            {"type":"toolCall","id":"a","name":"sessions_spawn","arguments":{"task":"Verify"}},
            {"type":"toolCall","id":"b","name":"ask_user","arguments":{}}
        ]}}),
        result("a","sessions_spawn",json!({"status":"accepted","childSessionKey":"agent:child"})),
        result("b","ask_user",json!({"status":"answered","answers":{"answers":{"q":["A","B"]}}})),
        user("Forwarded message","inter_session"),
        user("Reminder","internal_system"),
        json!({"type":"model_change","modelId":"b"}),
        json!({"type":"thinking_level_change","thinkingLevel":"high"}),
        json!({"type":"compaction","summary":"Summary"}),
        json!({"type":"message","message":{"role":"assistant","stopReason":"aborted","responseId":"r","usage":{"input":10}}}),
        json!({"type":"message","message":{"role":"assistant","stopReason":"error","errorMessage":"Something went wrong"}}),
        user("Retracted message","external_user")
    ].into_iter().enumerate(){event(&parent,"main",n as i64+1,value)}
    parent
        .execute(
            "DELETE FROM session_transcript_active_events WHERE event_seq=12",
            [],
        )
        .unwrap();
    let (list, rows) = timeline::list(&f, "OpenClaw", Arc::new(Copies::default()));
    assert_eq!(rows.len(), 1);
    let mut s = open(&list, &rows[0].id);
    assert_eq!(
        s.turns().iter().map(|v| v.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Answer,
            Speaker::Agent,
            Speaker::Automatic
        ]
    );
    assert_eq!(s.words(1).unwrap(), "A\nB");
    assert_eq!(
        s.info()
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(s.info().permissions, ["ask"]);
    assert_eq!(s.info().efforts, ["low", "high"]);
    assert_eq!(s.info().opened_from.as_deref(), Some("chat"));
    assert_eq!(s.info().cost, Some(10000));
    assert_eq!(s.info().interruptions, 1);
    let usage = s.info().tokens.unwrap();
    assert_eq!((usage.input, usage.cached, usage.output), (12, 1, 4));
    let all = steps(&s);
    assert_eq!(s.parts(0, true).unwrap()[0].text, "Reasoning");
    assert_eq!(s.parts(1, true).unwrap()[0].text, "Reply");
    let child = open(&list, all[2].subagent.as_ref().unwrap());
    assert_eq!(child.counts().messages, 0);
    assert_eq!(all[4].kind, StepKind::ModelChange);
    assert_eq!(s.parts(5, true).unwrap()[0].text, "Summary");
    assert_eq!(all[7].kind, StepKind::ServiceError);
    assert!(s.rules().is_empty());
    assert!(search(&s, "Retracted message").is_empty());
    parent.execute_batch("INSERT INTO session_transcript_active_events VALUES('main',12,12);UPDATE session_transcript_index_state SET updated_at=100;").unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(search(&s, "Retracted message").len(), 1);
}

#[test]
fn compressed_words_and_replies_are_reread_by_sequence_and_bad_events_are_skipped() {
    let f = Fixture::new();
    let db = db(&f, "p");
    window(&f, &db, "main", None);
    let insert = |seq: i64, bytes: &[u8], length: i64| {
        db.execute(
            "INSERT INTO transcript_events VALUES('main',?1,NULL,?2,?3)",
            params![seq, bytes, length],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_transcript_active_events VALUES('main',?1,?1)",
            [seq],
        )
        .unwrap();
    };
    let prompt = format!("{}问题", "字".repeat(5000));
    let value = user(&prompt, "external_user").to_string();
    let data = compress_to_vec(value.as_bytes(), CompressionLevel::Fastest);
    let len = value.len() as i64;
    insert(1, &data, len);
    insert(2, &data, len + 1);
    insert(3, &data, len - 1);
    insert(4, &data, 4 * 1024 * 1024 + 1);
    insert(5, b"invalid frame", len);
    insert(6, &data[..data.len() - 2], len);
    let reply = format!("{}答复", "长".repeat(5000));
    let response=json!({"type":"message","message":{"role":"assistant","content":[{"type":"text","text":reply}]}}).to_string();
    insert(
        7,
        &compress_to_vec(response.as_bytes(), CompressionLevel::Fastest),
        response.len() as i64,
    );
    event(&db, "main", 8, json!({"type":"future"}));
    let (list, rows) = timeline::list(&f, "OpenClaw", Arc::new(Copies::default()));
    let s = open(&list, &rows[0].id);
    assert_eq!(s.damaged(), 5);
    assert_eq!(s.unknown()["future"], 1);
    assert_eq!(s.words(0).unwrap(), prompt);
    assert_eq!(s.parts(0, true).unwrap()[0].text, reply);
    assert!(search(&s, "问题")[0].words);
    assert_eq!(search(&s, "答复")[0].steps, [0]);
}

#[test]
fn matched_tools_have_distinct_results_and_only_successful_edits_count() {
    let f = Fixture::new();
    let db = db(&f, "p");
    window(&f, &db, "main", None);
    event(&db, "main", 1, user("Test", "external_user"));
    event(
        &db,
        "main",
        2,
        json!({"type":"message","message":{"role":"assistant","content":[
            {"type":"toolCall","id":"a","name":"exec","arguments":{"command":"false"}},
            {"type":"toolCall","id":"b","name":"edit","arguments":{"path":"a","edits":[{"oldText":"a","newText":"b"}]}},
            {"type":"toolCall","id":"c","name":"write","arguments":{"path":"b","content":"Denied"}}
        ]}}),
    );
    event(
        &db,
        "main",
        3,
        result("c", "write", json!({"status":"forbidden"})),
    );
    event(
        &db,
        "main",
        4,
        result(
            "a",
            "exec",
            json!({"exitCode":1,"status":"failed","durationMs":30}),
        ),
    );
    event(&db, "main", 5, result("b", "edit", json!({"changed":true})));
    let (list, rows) = timeline::list(&f, "OpenClaw", Arc::new(Copies::default()));
    let s = open(&list, &rows[0].id);
    let all = steps(&s);
    assert_eq!(all[0].exit_code, Some(1));
    assert_eq!(all[0].duration, Some(30));
    assert_eq!(all[0].status, StepStatus::Failed);
    assert_eq!(all[2].status, StepStatus::Denied);
    assert_eq!(s.parts(1, true).unwrap()[0].text, "-a\n+b\n");
    assert_eq!(s.info().removed, 1);
    assert_eq!(s.files().len(), 1);
}

#[test]
fn only_projected_events_are_read_in_active_order_even_when_the_header_is_separate() {
    let f = Fixture::new();
    let db = db(&f, "p");
    window(&f, &db, "main", None);
    window(&f, &db, "empty", None);
    event(&db, "empty", 1, user("Retracted message", "external_user"));
    event(&db, "main", 1, user("Second message", "external_user"));
    event(&db, "main", 2, user("First message", "external_user"));
    db.execute_batch(
        "
        DELETE FROM session_transcript_active_events WHERE event_seq=0 OR session_id='empty';
        UPDATE session_transcript_active_events SET active_position=0 WHERE event_seq=2;
    ",
    )
    .unwrap();
    let (list, rows) = timeline::list(&f, "OpenClaw", Arc::new(Copies::default()));
    assert_eq!(rows.len(), 1);
    let s = open(&list, &rows[0].id);
    assert_eq!(s.words(0).unwrap(), "First message");
    assert_eq!(s.words(1).unwrap(), "Second message");
}

fn read_events(f: &Fixture, rows: &[Value]) -> layerglass_core::Session {
    let db = db(f, "p");
    window(f, &db, "main", None);
    event(&db, "main", 1, user("Test", "external_user"));
    for (i, row) in rows.iter().enumerate() {
        event(&db, "main", i as i64 + 2, row.clone());
    }
    let (list, rows) = timeline::list(f, "OpenClaw", Arc::new(Copies::default()));
    open(&list, &rows[0].id)
}

#[test]
fn only_plain_text_with_a_runtime_marker_is_automatic() {
    let f = Fixture::new();
    let s = read_events(
        &f,
        &[
            json!({"type":"message","message":{"role":"user","runtimeContext":{"retained":true},"content":[{"type":"text","text":"internal note"}]}}),
            json!({"type":"message","message":{"role":"user","runtimeContextCarrier":true,"content":"legacy context"}}),
            json!({"type":"message","message":{"role":"user","runtimeContextCarrier":true,"content":[{"type":"text","text":"mixed"},{"type":"image"}]}}),
        ],
    );
    assert_eq!(
        s.turns().iter().map(|v| v.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Automatic,
            Speaker::Automatic,
            Speaker::User
        ]
    );
    assert!(search(&s, "internal note").is_empty());
}

#[test]
fn forwarded_child_reply_does_not_change_the_model() {
    let f = Fixture::new();
    let s = read_events(
        &f,
        &[
            json!({"type":"message","message":{"role":"assistant","model":"example","provider":"demo","content":[{"type":"text","text":"delegating"}]}}),
            json!({"type":"message","message":{"role":"assistant","model":"delivery-mirror","provider":"openclaw","openclawDeliveryMirror":{"kind":"subagent-completion-direct"},"content":[{"type":"text","text":"from child"}]}}),
        ],
    );
    assert_eq!(
        s.info()
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["example"]
    );
    assert_eq!(s.turns()[1].speaker, Speaker::Agent);
    assert_eq!(s.words(1).unwrap(), "from child");
    assert_eq!(steps(&s).len(), 1);
}

fn call(id: &str, tool: &str, args: Value) -> Value {
    json!({"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":tool,"id":id,"arguments":args}]}})
}

#[test]
fn denied_commands_only_include_the_users_approval_note() {
    let f = Fixture::new();
    let s = read_events(
        &f,
        &[
            call("a", "exec", json!({"command":"example"})),
            result(
                "a",
                "exec",
                json!({"status":"failed","failureKind":"approval_required","approvalNote":{"decision":"deny","text":"use the local copy"}}),
            ),
            call("b", "exec", json!({})),
            result(
                "b",
                "exec",
                json!({"status":"failed","failureKind":"auto-review-denied","approvalReviews":[{"reason":"automatic"}]}),
            ),
        ],
    );
    assert_eq!(s.turns().len(), 2);
    assert_eq!(s.turns()[1].speaker, Speaker::Answer);
    assert_eq!(s.words(1).unwrap(), "use the local copy");
    assert_eq!(search(&s, "local copy")[0].turn, 1);
    assert_eq!(steps(&s)[0].status, StepStatus::Denied);
}

#[test]
fn delivery_failure_is_distinct_from_manual_and_policy_denials() {
    let f = Fixture::new();
    let s = read_events(
        &f,
        &[
            call("a", "ask_user", json!({})),
            result("a", "ask_user", json!({"status":"delivery_failed"})),
            call("b", "ask_user", json!({})),
            result(
                "b",
                "ask_user",
                json!({"status":"action_unresolved","reason":"declined"}),
            ),
            call("c", "exec", json!({})),
            result(
                "c",
                "exec",
                json!({"status":"failed","failureKind":"policy-denied","code":"SYSTEM_RUN_DENIED","exitCode":null}),
            ),
        ],
    );
    let all = steps(&s);
    assert_eq!(all[0].status, StepStatus::Failed);
    assert_eq!(all[1].status, StepStatus::Denied);
    assert_eq!(all[2].status, StepStatus::Denied);
    assert_eq!(s.counts().failures, 1);
}

#[test]
fn patch_counts_only_parseable_sections_confirmed_by_the_result() {
    let f = Fixture::new();
    let patch = "*** Begin Patch\n*** Add File: one.md\n+hello\n+more\n*** Update File: two.md\n@@\n-before\n+after\n*** Add File: ignored.md\n+ignored\n*** Update File: bad.md\n@@\n+partial\ninvalid\n*** Delete File: old.md\n*** End Patch";
    let s = read_events(
        &f,
        &[
            call("a", "apply_patch", json!({"input":patch})),
            result(
                "a",
                "apply_patch",
                json!({"summary":{"added":["one.md"],"modified":["two.md","bad.md"],"deleted":["old.md"]}}),
            ),
        ],
    );
    let mut files: Vec<_> = s
        .files()
        .into_iter()
        .map(|f| (f.path, f.added, f.removed))
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            ("bad.md".into(), 0, 0),
            ("old.md".into(), 0, 0),
            ("one.md".into(), 2, 0),
            ("two.md".into(), 1, 1)
        ]
    );
    assert_eq!((s.info().added, s.info().removed), (3, 1));
    assert!(
        s.parts(0, true)
            .unwrap()
            .iter()
            .any(|p| p.text.contains("+after"))
    );
}

#[test]
fn patch_groups_diffs_by_file_and_uses_the_destination_of_a_move() {
    let f = Fixture::new();
    let patch = "*** Begin Patch\n*** Update File: a\n*** Move to: b\n@@\n--- old\n+++ new\n@@ next\n+extra\n*** End of File\n*** Add File: .env\n+GREETING=private_example\n*** End Patch";
    let s = read_events(
        &f,
        &[
            call("a", "apply_patch", json!({"input":patch})),
            result(
                "a",
                "apply_patch",
                json!({"summary":{"added":[".env"],"modified":["b"]}}),
            ),
        ],
    );
    let moved = s.files().into_iter().find(|item| item.path == "b").unwrap();
    assert_eq!((moved.added, moved.removed), (2, 1));
    let parts = s.parts(0, true).unwrap();
    assert_eq!(parts[0].file.as_deref(), Some("b"));
    assert!(parts[0].text.contains("+++ new"));
    assert_eq!(parts[1].file.as_deref(), Some(".env"));
    assert!(!parts.iter().any(|p| p.text.contains("private_example")));
}

#[test]
fn exec_settings_compaction_and_agent_metadata_are_separate_from_output() {
    use layerglass_core::model::{StepFact::*, UsedKind};
    let f = Fixture::new();
    let s = read_events(
        &f,
        &[
            json!({"type":"message","message":{"role":"assistant","provider":"demo","model":"one","usage":{"input":4,"output":3},"content":[
                {"type":"toolCall","name":"exec","id":"cmd","arguments":{"command":"sleep","workdir":f.path("demo/jobs"),"timeout":5,"background":true}},
                {"type":"toolCall","name":"sessions_spawn","id":"agent","arguments":{"agentId":"design","model":"two"}},
                {"type":"toolCall","name":"web_fetch","id":"url","arguments":{}},
                {"type":"toolCall","name":"mcp__docs__find","id":"query","arguments":{}}
            ]}}),
            json!({"type":"message","message":{"role":"toolResult","toolCallId":"cmd","details":{"exitCode":0,"truncated":true,"timedOut":true},"content":"one\ntwo"}}),
            json!({"type":"message","message":{"role":"toolResult","toolCallId":"url","details":{"status":200,"count":3}}}),
            json!({"type":"compaction","tokensBefore":91,"summary":"short"}),
        ],
    );
    let p = s.previews(&[0, 1, 2, 3, 4]);
    assert_eq!(p[0].line, "two");
    for fact in [
        Folder {
            path: "jobs".into(),
        },
        Background,
        TimeLimit { ms: 5000 },
        TimedOut,
        Truncated,
    ] {
        assert!(p[0].facts.contains(&fact), "{:?}", p[0]);
    }
    assert_eq!(
        p[1].facts,
        [
            Agent {
                name: "design".into()
            },
            Model { name: "two".into() }
        ]
    );
    assert_eq!(
        p[2].facts,
        [
            Http {
                code: 200,
                text: String::new()
            },
            Found {
                matches: Some(3),
                files: None
            }
        ]
    );
    assert_eq!(
        p[3].facts,
        [Server {
            name: "docs".into()
        }]
    );
    assert_eq!(
        p[4].facts,
        [Context {
            before: 91,
            after: None
        }]
    );
    let i = s.info();
    assert_eq!(i.context.unwrap().used, 7);
    assert_eq!(i.tokens, s.turns()[0].tokens);
    assert_eq!(i.models[0].tokens, i.tokens);
    assert_eq!(i.provider.as_deref(), Some("demo"));
    assert!(i.used.iter().any(|u| u.kind == UsedKind::Subagent));
}

#[test]
fn the_list_leaves_out_a_model_that_may_have_changed() {
    let f = Fixture::new();
    let store = db(&f, "main");
    window(&f, &store, "main", None);
    let reply = |model: &str| json!({"type":"message","message":{"role":"assistant","model":model,"content":[{"type":"text","text":"OK"}]}});
    event(
        &store,
        "main",
        1,
        json!({"type":"model_change","modelId":"a"}),
    );
    event(&store, "main", 2, user("Request", "external_user"));
    event(&store, "main", 3, reply("b"));
    let listed = |f: &Fixture| timeline::list(f, "OpenClaw", Arc::new(Copies::default()));
    assert_eq!(listed(&f).1[0].model.as_deref(), Some("b"));
    for n in 4..30 {
        event(&store, "main", n, result("x", "exec", json!({})));
    }
    let (list, rows) = listed(&f);
    assert_eq!(rows[0].model, None);
    assert_eq!(
        open(&list, &rows[0].id).summary().model.as_deref(),
        Some("b")
    );
}
