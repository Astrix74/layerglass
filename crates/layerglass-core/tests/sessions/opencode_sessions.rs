#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::copies::Copies;
use crate::fixtures::Fixture;
use crate::matches::search;
use crate::projects;
use crate::timeline::{self, lines, open, steps};
use layerglass_core::model::{RuleNow, Speaker, StepKind, StepStatus};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering};

fn fixture() -> (Fixture, Connection) {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", "{}");
    let path = f.home(".local/share/opencode/opencode.db", "");
    let db = Connection::open(path).unwrap();
    db.execute_batch("
        PRAGMA journal_mode=WAL;
        CREATE TABLE session_v2(id TEXT,directory TEXT,parent_id TEXT,title TEXT,version TEXT,time_created INTEGER,time_updated INTEGER,cost REAL,tokens_input INTEGER,tokens_output INTEGER,tokens_reasoning INTEGER,tokens_cache_read INTEGER,tokens_cache_write INTEGER);
        CREATE TABLE session_message(id TEXT,session_id TEXT,type TEXT,seq INTEGER,time_updated INTEGER,data TEXT);
        CREATE TABLE session_part(message_id TEXT,session_id TEXT,ordinal INTEGER,time_updated INTEGER,data TEXT);
        CREATE INDEX by_message ON session_part(session_id,message_id,ordinal);
        CREATE TABLE instruction_state(session_id TEXT,initial_values TEXT);
        CREATE TABLE instruction_blob(hash TEXT,value TEXT);
        INSERT INTO instruction_state VALUES('main','{\"core/instructions\":\"first\"}');").unwrap();
    let rule = f.home("shop/AGENTS.md", "Rules");
    db.execute(
        "INSERT INTO instruction_blob VALUES('first',?1)",
        [json!([{"path":rule,"content":"Rules"}]).to_string()],
    )
    .unwrap();
    for (id, parent) in [("main", None), ("child", Some("main")), ("skip", None)] {
        db.execute(
            "INSERT INTO session_v2 VALUES(?1,?2,?3,'Experiment','2.6.7',1,10,0.123,2,4,5,6,7)",
            params![id, f.path("shop").to_str().unwrap(), parent],
        )
        .unwrap();
        let value = if id == "skip" {
            layerglass_core::agents::MARKER
        } else {
            "Test"
        };
        db.execute(
            "INSERT INTO session_message VALUES(?1,?1,'user',1,2,?2)",
            params![id, json!({"text":value,"time":{"created":2}}).to_string()],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO session_message VALUES('a','main','assistant',2,3,?1)",
        [
            json!({"model":{"id":"a","variant":"high"},"content":[],"time":{"created":3}})
                .to_string(),
        ],
    )
    .unwrap();
    (f, db)
}

#[test]
fn global_project_sessions_match_the_recorded_working_directory() {
    let (f, db) = fixture();
    db.execute_batch(
        "ALTER TABLE session_v2 ADD COLUMN project_id TEXT DEFAULT 'global';
        ALTER TABLE session_v2 ADD COLUMN time_archived INTEGER;
        CREATE TABLE project(id,worktree,time_updated,time_active,time_archived);
        INSERT INTO project VALUES('global','/',0,0,NULL);",
    )
    .unwrap();
    projects::check(&f, ".local/share/opencode/opencode.db", 1);
}

fn part(db: &Connection, n: i32, value: Value) {
    db.execute(
        "INSERT INTO session_part VALUES('a','main',?1,4,?2)",
        params![n, lines(&[value])],
    )
    .unwrap();
}

#[test]
fn opencode_parts_answers_rules_and_totals() {
    let (f, db) = fixture();
    let tool = |name: &str, state: Value| json!({"type":"tool","name":name,"state":state,"time":{"created":3,"completed":5}});
    for (n,v) in [
        json!({"type":"reasoning","text":"Reasoning"}),
        json!({"type":"text","text":"Reply"}),
        tool("shell",json!({"status":"completed","input":{"command":"false"},"metadata":{"exit":1},"content":[{"type":"text","text":"Error"}]})),
        tool("edit",json!({"status":"completed","input":{"path":"a"},"metadata":{"files":[{"file":"a","patch":"-a\n+b","additions":1,"deletions":1}]}})),
        tool("read",json!({"status":"error","error":{"message":"Permission denied: read"}})),
        tool("subagent",json!({"status":"completed","metadata":{"sessionID":"child"}})),
        tool("question",json!({"status":"completed","metadata":{"answers":[["Answer"]]}}))
    ].into_iter().enumerate(){part(&db,n as i32,v)}
    for (n, (kind, data)) in [
        ("synthetic", json!({"text":"Automatic"})),
        (
            "system",
            json!({"text":"<background-result kind=\"subagent\">Task"}),
        ),
        ("model-switched", json!({"model":{"id":"b"}})),
        ("compaction", json!({"summary":"Summary"})),
        ("idle", json!({"outcome":"interrupted"})),
        (
            "idle",
            json!({"outcome":"failed","error":{"message":"Network error"}}),
        ),
        (
            "assistant",
            json!({"content":[{"type":"text","text":"Embedded reply"}]}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO session_message VALUES(?1,'main',?2,?3,6,?4)",
            params![format!("m{n}"), kind, n as i64 + 3, data.to_string()],
        )
        .unwrap();
    }
    let (list, rows) = timeline::list(&f, "OpenCode", Arc::new(Copies::default()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].last_active, Some(10));
    assert_eq!(rows[0].size, None);
    let s = open(&list, &rows[0].id);
    assert!(s.summary().size.is_some_and(|size| size > 0));
    assert_eq!(s.rules()[0].now, RuleNow::Same);
    assert_eq!(s.rule_text(0).unwrap().text, "Rules");
    let all = steps(&s);
    assert_eq!(
        s.info()
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(s.info().efforts, ["high"]);
    assert_eq!(s.info().cost, Some(123000));
    let usage = s.info().tokens.unwrap();
    assert_eq!(
        (usage.input, usage.cached, usage.output, usage.thinking),
        (9, 6, 9, Some(5))
    );
    assert_eq!(s.info().interruptions, 1);
    assert_eq!(s.info().added, 1);
    assert_eq!(s.parts(0, true).unwrap()[0].text, "Reasoning");
    assert_eq!(all[2].status, StepStatus::Failed);
    assert_eq!(all[2].exit_code, Some(1));
    assert_eq!(s.parts(2, true).unwrap()[1].text, "Error");
    assert_eq!(s.parts(3, true).unwrap()[0].text, "-a\n+b");
    assert_eq!(all[4].status, StepStatus::Denied);
    assert_eq!(
        open(&list, all[5].subagent.as_ref().unwrap())
            .counts()
            .messages,
        0
    );
    assert_eq!(s.words(1).unwrap(), "Answer");
    assert_eq!(
        s.turns().iter().map(|v| v.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Answer,
            Speaker::Automatic,
            Speaker::Agent
        ]
    );
    assert_eq!(all[7].kind, StepKind::ModelChange);
    assert_eq!(s.parts(8, true).unwrap()[0].text, "Summary");
    assert_eq!(all[10].kind, StepKind::ServiceError);
    assert_eq!(s.parts(11, true).unwrap()[0].text, "Embedded reply");
}

#[test]
fn refreshed_rows_keep_the_indexed_copy_until_success() {
    let (f, db) = fixture();
    let old = format!("{}旧版", "长".repeat(3000));
    part(&db, 1, json!({"type":"text","text":old}));
    let copies = Arc::new(Copies::default());
    let (list, rows) = timeline::list(&f, "OpenCode", copies.clone());
    let path = |n: usize| copies.1.lock().unwrap()[n].clone();
    assert!(!path(0).exists());
    let mut s = open(&list, &rows[0].id);
    s.read(&|| false).unwrap();
    assert_eq!(copies.0.load(Ordering::Relaxed), 2);
    db.execute("UPDATE session_v2 SET time_updated=30 WHERE id='child'", [])
        .unwrap();
    s.read(&|| false).unwrap();
    assert!(path(1).exists() && !path(2).exists());
    db.execute(
        "UPDATE session_part SET time_updated=40,data=?1",
        [json!({"type":"text","text":"New version"}).to_string()],
    )
    .unwrap();
    assert_eq!(search(&s, "旧版").len(), 1);
    assert_eq!(s.parts(0, true).unwrap()[0].text, old);
    assert_eq!(s.words(0).unwrap(), "Test");
    assert_eq!(copies.0.load(Ordering::Relaxed), 3);
    s.read(&|| true).unwrap();
    assert!(s.summary().counts.is_none());
    assert!(path(1).exists() && !path(3).exists());
    s.read(&|| false).unwrap();
    assert!(!path(1).exists() && path(4).exists());
    assert_eq!(s.parts(0, true).unwrap()[0].text, "New version");
    assert!(search(&s, "旧版").is_empty());
    drop(s);
    assert!(!path(4).exists());
}

#[test]
#[ignore]
fn rebuild_opencode_session() {
    let (f, db) = fixture();
    let tx = db.unchecked_transaction().unwrap();
    for i in 0..5000 {
        part(&tx, i, json!({"type":"text","text":"x".repeat(1024)}))
    }
    tx.commit().unwrap();
    let (list, rows) = timeline::list(&f, "OpenCode", Arc::new(Copies::default()));
    let mut s = open(&list, &rows[0].id);
    part(&db, 5000, json!({"type":"text","text":"Latest"}));
    let start = std::time::Instant::now();
    s.read(&|| false).unwrap();
    eprintln!("rebuilt 5001 parts in {:?}", start.elapsed());
    assert_eq!(s.turns()[0].steps, 5001);
}

#[test]
fn a_removed_or_moved_database_session_no_longer_opens_under_its_listed_id() {
    let (f, db) = fixture();
    let (list, rows) = timeline::list(&f, "OpenCode", Arc::new(Copies::default()));
    let mut s = open(&list, &rows[0].id);
    for sql in [
        "UPDATE session_v2 SET directory='elsewhere' WHERE id='main'",
        "DELETE FROM session_v2 WHERE id='main'",
    ] {
        db.execute(sql, []).unwrap();
        assert!(matches!(
            s.read(&|| false),
            Err(layerglass_core::SessionError::SessionGone)
        ));
        assert!(search(&s, "Test").is_empty());
    }
}

#[test]
fn replacing_the_database_rebuilds_even_when_the_message_times_match() {
    let (f, db) = fixture();
    part(&db, 0, json!({"type":"text","text":"旧版"}));
    drop(db);
    let (list, rows) = timeline::list(&f, "OpenCode", Arc::new(Copies::default()));
    let mut s = open(&list, &rows[0].id);
    let path = f.path(".local/share/opencode/opencode.db");
    let next = path.with_extension("next");
    std::fs::copy(&path, &next).unwrap();
    let db = Connection::open(&next).unwrap();
    db.execute(
        "UPDATE session_part SET data=?1",
        [json!({"type":"text","text":"New version"}).to_string()],
    )
    .unwrap();
    drop(db);
    std::fs::rename(next, path).unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(s.parts(0, true).unwrap()[0].text, "New version");
    assert!(search(&s, "旧版").is_empty());
}

fn read_messages(messages: &[(&str, Value)]) -> (Fixture, layerglass_core::Session) {
    let (f, db) = fixture();
    for (i, (kind, msg)) in messages.iter().enumerate() {
        db.execute(
            "INSERT INTO session_message VALUES(?1,'main',?2,?3,?3,?4)",
            params![format!("extra{i}"), kind, i as i64 + 3, msg.to_string()],
        )
        .unwrap();
    }
    let (list, rows) = timeline::list(&f, "OpenCode", Arc::new(Copies::default()));
    (f, open(&list, &rows[0].id))
}

#[test]
fn embedded_answers_expand_and_search_their_own_block() {
    let answer = |value: &str| {
        json!({"type":"tool","name":"question","state":{
        "status":"completed","metadata":{"answers":[[value]]}}})
    };
    let long = format!("{}结尾", "乙".repeat(3000));
    let (_f, s) = read_messages(&[("assistant", json!({"content":[answer("甲"),answer(&long)]}))]);
    assert_eq!(s.words(1).unwrap(), "甲");
    assert_eq!(s.words(2).unwrap(), long);
    let hits = search(&s, "结尾");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].turn, 2);
    assert!(hits[0].words);
}

#[test]
fn exited_shell_keeps_status_output_and_truncation() {
    let shell = |exit, cut| {
        (
            "shell",
            json!({"shellID":"sh","command":"example","status":"exited","exit":exit,
        "output":{"output":"build log","truncated":cut},"time":{"created":20,"completed":30}}),
        )
    };
    let (_f, s) = read_messages(&[shell(3, true), shell(0, false)]);
    let all = steps(&s);
    assert_eq!(all[0].exit_code, Some(3));
    assert_eq!(all[0].status, StepStatus::Failed);
    assert_eq!(all[1].status, StepStatus::Done);
    assert_eq!(s.counts().failures, 1);
    for n in [0, 1] {
        let parts = s.parts(n, true).unwrap();
        assert_eq!(parts[1].text, "build log");
        assert_eq!(parts[1].shortened, n == 0);
        assert!(!parts[0].shortened);
    }
}

#[test]
fn shell_metadata_distinguishes_interruption_timeout_and_failure() {
    let shell = |state| json!({"type":"tool","name":"shell","state":state});
    let (_f, s) = read_messages(&[(
        "assistant",
        json!({"content":[
            shell(json!({"status":"error","error":{"message":"stopped"},"metadata":{"interrupted":true}})),
            shell(json!({"status":"completed","content":[{"type":"text","text":"timeout"}],"metadata":{"status":"timeout","timeout":true}})),
            shell(json!({"status":"error","error":{"message":"bad input"}})),
            shell(json!({"status":"completed","metadata":{"timeout":true}}))
        ]}),
    )]);
    let all = steps(&s);
    assert_eq!(all[0].status, StepStatus::Interrupted);
    assert!(all[1].title.contains("timeout"));
    for (n, reason) in [(1, "timeout"), (2, "bad input"), (3, "timeout")] {
        assert_eq!(all[n].status, StepStatus::Failed);
        assert!(
            s.parts(n as u32, true)
                .unwrap()
                .iter()
                .any(|p| p.text == reason)
        );
    }
    assert_eq!(s.counts().failures, 3);
}

#[test]
fn compaction_keeps_its_result_and_failure_message() {
    let (_f, s) = read_messages(&[
        (
            "compaction",
            json!({"status":"running","summary":"partial"}),
        ),
        (
            "compaction",
            json!({"status":"completed","summary":"summary"}),
        ),
        (
            "compaction",
            json!({"status":"failed","reason":"auto","error":{"message":"summary failed"}}),
        ),
    ]);
    let all = steps(&s);
    assert_eq!(all[0].status, StepStatus::Unfinished);
    assert_eq!(all[1].status, StepStatus::Done);
    assert_eq!(all[2].kind, StepKind::Compaction);
    assert_eq!(all[2].status, StepStatus::Failed);
    assert_eq!(s.parts(2, true).unwrap()[0].text, "summary failed");
}

#[test]
fn retry_shows_its_time_and_final_errors_appear_once() {
    let retry = json!({"attempt":1,"at":30,"error":{"message":"temporary outage","status":503}});
    let (_f, s) = read_messages(&[
        ("assistant", json!({"time":{"created":20},"retry":retry})),
        (
            "assistant",
            json!({"retry":retry,"error":{"message":"offline"}}),
        ),
        (
            "idle",
            json!({"outcome":"failed","error":{"message":"offline"}}),
        ),
    ]);
    let all = steps(&s);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].kind, StepKind::ServiceError);
    assert_eq!(all[0].time, Some(30));
    assert_eq!(all[0].title, "temporary outage");
    assert_eq!(s.parts(0, true).unwrap()[0].text, "temporary outage");
    assert_eq!(s.parts(1, true).unwrap()[0].text, "offline");
}

#[test]
fn idle_marks_the_end_of_a_turn() {
    let (_f, s) = read_messages(&[
        (
            "assistant",
            json!({"content":[{"type":"text","text":"working"}]}),
        ),
        ("user", json!({"text":"wait"})),
        ("idle", json!({"outcome":"succeeded"})),
        ("user", json!({"text":"next"})),
    ]);
    assert_eq!(s.turns()[1].speaker, Speaker::Interjection);
    assert_eq!(s.turns()[2].speaker, Speaker::User);
}

#[test]
fn reasoning_duration_uses_only_the_block_times() {
    let (_f, s) = read_messages(&[(
        "assistant",
        json!({"time":{"created":1,"completed":60},"content":[
            {"type":"reasoning","text":"thought","time":{"created":20,"completed":40}},
            {"type":"reasoning","text":"still thinking","time":{"created":41}}
        ]}),
    )]);
    let all = steps(&s);
    assert_eq!(all[0].duration, Some(20));
    assert_eq!(all[1].duration, None);
}

#[test]
fn details_use_the_right_embedded_block_and_the_request_usage() {
    use layerglass_core::model::{StepFact::*, UsedKind};
    let tool = |name: &str, input: Value, metadata: Value| json!({"type":"tool","name":name,"state":{"status":"completed","input":input,"metadata":metadata}});
    let (_f, s) = read_messages(&[
        (
            "assistant",
            json!({"model":{"id":"a"},"tokens":{"input":2,"output":4,"reasoning":5,"cache":{"read":6,"write":7}},"content":[
            tool("shell",json!({"command":"check","description":"build","workdir":"src","timeout":8,"background":true}),json!({"truncated":true,"exit":0,"status":"timeout"})),
            tool("grep",json!({}),json!({"matches":2})),
            tool("glob",json!({}),json!({"count":4})),
            tool("mcp.docs.query",json!({}),json!({})),
            tool("skill",json!({}),json!({"name":"release"})),
            tool("webfetch",json!({}),json!({"outputPath":"saved"})),
            tool("execute",json!({}),json!({"toolCalls":[{},{}]}))
        ],"retry":{"attempt":3,"error":{"message":"retry"}}}),
        ),
        ("compaction", json!({"reason":"auto","status":"completed"})),
        ("agent-switched", json!({"agent":"builder"})),
        (
            "assistant",
            json!({"content":[tool("subagent",json!({"agent":"builder"}),json!({}))]}),
        ),
    ]);
    let facts = |n| s.details(n).unwrap().facts;
    for f in [
        Purpose {
            text: "build".into(),
        },
        TimeLimit { ms: 8 },
        Background,
        TimedOut,
        Truncated,
        Folder { path: "src".into() },
    ] {
        assert!(facts(0).contains(&f));
    }
    assert_eq!(
        facts(1),
        [Found {
            matches: Some(2),
            files: None
        }]
    );
    assert_eq!(
        facts(2),
        [Found {
            matches: None,
            files: Some(4)
        }]
    );
    assert_eq!(
        facts(3),
        [Server {
            name: "docs".into()
        }]
    );
    assert_eq!(
        facts(5),
        [SavedOutput {
            path: "saved".into()
        }]
    );
    assert_eq!(facts(6), [Operations { count: 2 }]);
    assert_eq!(
        facts(7),
        [Retry {
            attempt: 3,
            limit: None
        }]
    );
    assert_eq!(facts(8), [Automatic { on: true }]);
    assert_eq!(steps(&s)[9].kind, StepKind::Notice);
    assert_eq!(
        facts(10),
        [Agent {
            name: "builder".into()
        }]
    );
    let i = s.info();
    assert_eq!(i.models[0].tokens, i.tokens);
    assert_eq!(i.tokens, s.turns()[0].tokens);
    assert_eq!(i.context.unwrap().used, 24);
    assert!(
        i.used
            .iter()
            .any(|u| u.kind == UsedKind::Skill && u.name == "release")
    );
    assert_eq!(s.previews(&[6, 5, 3, 1])[0].facts, facts(6));
}
