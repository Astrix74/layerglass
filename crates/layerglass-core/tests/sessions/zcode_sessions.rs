#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use crate::copies::Copies;
use crate::fixtures::Fixture;
use crate::matches::search;
use crate::projects;
use crate::timeline::{self, lines, open, steps};
use layerglass_core::model::{Speaker, StepKind, StepStatus};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::sync::Arc;

fn session(f: &Fixture) -> Connection {
    f.home(".zcode/cli/config.json", "{}");
    let db = Connection::open(f.home(".zcode/cli/db/db.sqlite", "")).unwrap();
    db.execute_batch("CREATE TABLE session(id TEXT, directory TEXT,parent_id TEXT,task_type TEXT,title TEXT,version TEXT,time_created INTEGER,time_updated INTEGER,time_deleted INTEGER);
    CREATE TABLE message(id TEXT,session_id TEXT,sequence INTEGER,time_created INTEGER,time_updated INTEGER,data TEXT);
    CREATE TABLE part(id TEXT,message_id TEXT,session_id TEXT,sequence INTEGER,time_created INTEGER,time_updated INTEGER,data TEXT);
    CREATE INDEX by_message ON part(session_id,message_id,sequence);").unwrap();
    for (id, kind) in [
        ("main", "interactive"),
        ("sess_subagent_a", "subagent_child"),
        ("fork", "fork"),
        ("hidden", "interactive"),
    ] {
        db.execute(
            "INSERT INTO session VALUES(?1,?2,?3,?4,?1,'4.2.0',1,10,?5)",
            params![
                id,
                f.path("shop").to_str().unwrap(),
                (id != "main").then_some("main"),
                kind,
                (id == "hidden").then_some(10)
            ],
        )
        .unwrap();
        db.execute("INSERT INTO message VALUES(?1,?1,1,1,1,?2)",params![id,json!({"role":"user","modelSelection":{"modelId":"old"},"contextSnapshot":{"envInfo":{"gitBranch":"main"}}}).to_string()]).unwrap();
        db.execute(
            "INSERT INTO part VALUES('p',?1,?1,0,1,1,?2)",
            params![id, json!({"type":"text","text":"Question"}).to_string()],
        )
        .unwrap();
    }
    db
}

#[test]
fn cli_sessions_without_an_owner_column_match_their_project_including_forks() {
    let f = Fixture::new();
    f.home("shop/README", "");
    let db = session(&f);
    db.execute_batch("ALTER TABLE session ADD COLUMN time_archived INTEGER;")
        .unwrap();
    projects::check(&f, ".zcode/cli/db/db.sqlite", 2);
}

fn message(db: &Connection, seq: i32, data: Value, parts: &[Value]) {
    let name = format!("msg_{seq}");
    db.execute(
        "INSERT INTO message VALUES(?1,'main',?2,?2,?2,?3)",
        params![name, seq, data.to_string()],
    )
    .unwrap();
    for (n, value) in parts.iter().enumerate() {
        db.execute(
            "INSERT INTO part VALUES('p',?1,'main',?2,?2,?2,?3)",
            params![name, n as i32, lines(std::slice::from_ref(value))],
        )
        .unwrap();
    }
}

#[test]
fn zcode_uses_message_origin_and_counts_reply_usage_only_once() {
    let f = Fixture::new();
    let db = session(&f);
    let tokens = json!({"input":12,"output":9,"reasoning":3,"cache":{"read":4,"write":2}});
    message(
        &db,
        2,
        json!({"role":"assistant","modelId":"old","reasoningLevel":"high","cost":0.02,"tokens":tokens}),
        &[
            json!({"type":"reasoning","text":"Thinking"}),
            json!({"type":"text","text":"Content"}),
            json!({"type":"step-finish","tokens":tokens}),
            json!({"type":"timeline","timelineType":"model_change","toModelSelection":{"modelId":"new"}}),
            json!({"type":"compaction","timelineText":"Summary"}),
        ],
    );
    message(
        &db,
        3,
        json!({"role":"user","synthetic":true,"source":"subagent_message"}),
        &[json!({"type":"text","text":"Another agent"})],
    );
    message(
        &db,
        4,
        json!({"role":"user","semantics":{"origin":"system"}}),
        &[json!({"type":"text","text":"Automatic"})],
    );
    message(
        &db,
        5,
        json!({"role":"assistant","error":{"name":"turn_cancelled"}}),
        &[],
    );
    message(
        &db,
        6,
        json!({"role":"assistant","error":{"name":"Service","data":{"message":"Service error"}}}),
        &[],
    );
    message(
        &db,
        7,
        json!({"role":"assistant"}),
        &[
            json!({"type":"tool","tool":"AskUserQuestion","state":{"status":"completed","input":{"answers":{"Choice":"Continue"}}}}),
        ],
    );
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    assert_eq!(rows.len(), 2);
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    let s = open(&list, id);
    assert_eq!(s.summary().subagents, 1);
    assert_eq!(s.summary().branch.as_deref(), Some("main"));
    assert_eq!(
        s.info()
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["old", "new"]
    );
    assert_eq!(s.info().efforts, ["high"]);
    assert_eq!(s.info().interruptions, 1);
    assert_eq!(s.info().cost, Some(20000));
    let usage = s.info().tokens.unwrap();
    assert_eq!(
        (usage.input, usage.cached, usage.output, usage.thinking),
        (8, 4, 9, Some(3))
    );
    assert_eq!(
        s.turns().iter().map(|v| v.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Agent,
            Speaker::Automatic,
            Speaker::Answer
        ]
    );
    assert_eq!(s.words(3).unwrap(), "Continue");
    assert_eq!(s.counts().messages, 2);
    assert!(search(&s, "Another agent").is_empty());
    assert_eq!(search(&s, "Content")[0].steps, [1]);
    assert_eq!(s.parts(0, true).unwrap()[0].text, "Thinking");
    assert_eq!(s.parts(3, true).unwrap()[0].text, "Summary");
    assert_eq!(steps(&s)[5].kind, StepKind::ServiceError);
    assert!(s.rules().is_empty());
}

#[test]
fn tool_results_retain_exit_code_patch_denial_answer_and_child() {
    let f = Fixture::new();
    let db = session(&f);
    let tool = |name: &str, state: Value| json!({"type":"tool","tool":name,"state":state});
    message(
        &db,
        2,
        json!({"role":"assistant"}),
        &[
            tool(
                "Bash",
                json!({"status":"error","input":{"command":"false"},"error":"Exit code 2\nFailed","time":{"start":10,"end":25}}),
            ),
            tool(
                "Edit",
                json!({"status":"completed","input":{"file_path":"a"},"metadata":{"display":{"kind":"file_diff","filePath":"a","additions":1,"deletions":1,"structuredPatch":[{"oldStart":1,"newStart":1,"oldLines":1,"newLines":1,"lines":["-a","+b"]}]}}}),
            ),
            tool(
                "Write",
                json!({"status":"error","error":"Permission denied: Write","input":{"file_path":"b"}}),
            ),
            tool(
                "Agent",
                json!({"status":"completed","output":"agentId: a (continue)"}),
            ),
            tool(
                "AskUserQuestion",
                json!({"status":"completed","input":{"answers":{"Choice":"Continue"}}}),
            ),
            tool("Read", json!({"status":"running"})),
        ],
    );
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    let mut s = open(&list, id);
    let all = steps(&s);
    assert_eq!(all[0].duration, Some(15));
    assert_eq!(all[0].exit_code, Some(2));
    assert_eq!(all[0].status, StepStatus::Failed);
    assert_eq!(s.files().len(), 1);
    assert_eq!(s.info().added, 1);
    assert!(s.parts(1, true).unwrap()[0].text.contains("-a\n+b"));
    assert_eq!(all[2].status, StepStatus::Denied);
    assert_eq!(
        open(&list, all[3].subagent.as_ref().unwrap()).turns()[0].speaker,
        Speaker::Agent
    );
    assert_eq!(s.words(1).unwrap(), "Continue");
    assert_eq!(all[5].status, StepStatus::Unfinished);
    db.execute(
        "UPDATE part SET data=?1,time_updated=50 WHERE sequence=5",
        [tool("Read", json!({"status":"completed","output":"New result"})).to_string()],
    )
    .unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(steps(&s)[5].status, StepStatus::Done);
}

#[test]
fn refreshing_the_database_updates_the_title_with_the_same_copy() {
    let f = Fixture::new();
    let db = session(&f);
    let copies = Arc::new(Copies::default());
    let (list, rows) = timeline::list(&f, "ZCode", copies.clone());
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    let mut s = open(&list, id);
    db.execute(
        "UPDATE session SET title='New title',time_updated=11 WHERE id='main'",
        [],
    )
    .unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(s.summary().title, "New title");
    db.execute("UPDATE session SET title=NULL WHERE id='main'", [])
        .unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(s.summary().title, "Question");
    assert_eq!(copies.0.load(std::sync::atomic::Ordering::Relaxed), 4);
}

fn read_parts(parts: &[Value]) -> (Fixture, layerglass_core::Session) {
    let f = Fixture::new();
    let db = session(&f);
    message(&db, 2, json!({"role":"assistant"}), parts);
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    (f, open(&list, id))
}

#[test]
fn structured_feedback_preserves_its_origin_in_database_sessions() {
    let f = Fixture::new();
    let db = session(&f);
    let notes = json!([{"text":"earlier reply","annotation":"keep this note"}]);
    let body =
        format!("# Response annotations:\n<response-annotations>{notes}</response-annotations>");
    message(
        &db,
        2,
        json!({"role":"user"}),
        &[json!({"type":"text","text":body})],
    );
    message(
        &db,
        3,
        json!({"role":"user","synthetic":true}),
        &[json!({"type":"text","text":body})],
    );
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    let s = open(&list, id);
    assert_eq!(s.turns()[1].text, "keep this note");
    assert_eq!(s.words(1).unwrap(), "keep this note");
    assert_eq!(s.turns()[1].fragments.len(), 1);
    assert_eq!(s.turns()[2].speaker, Speaker::Automatic);
    assert_eq!(s.review_inputs().count(), 2);
}

#[test]
fn answers_keep_user_notes_in_question_order_without_option_previews() {
    let (_f, s) = read_parts(&[
        json!({"type":"tool","tool":"AskUserQuestion","state":{"status":"completed","input":{
        "questions":[{"question":"target?"},{"question":"color?"}],
        "answers":{"target?":"shop","color?":"blue"},
        "annotations":{"target?":{"notes":"only the checkout page","preview":"sample"}}}}}),
    ]);
    assert_eq!(s.turns()[1].speaker, Speaker::Answer);
    assert_eq!(s.words(1).unwrap(), "shop\nonly the checkout page\nblue");
    assert_eq!(search(&s, "checkout")[0].turn, 1);
    assert!(search(&s, "sample").is_empty());
}

#[test]
fn timeline_compaction_preserves_outcomes_and_failure_reasons() {
    let event = |status, reason| json!({"type":"timeline","timelineType":"context_compaction","status":status,"reason":reason,"time":{"start":1,"end":2}});
    let (_f, s) = read_parts(&[
        event("started", ""),
        event("completed", ""),
        event("interrupted", ""),
        event("cancelled", ""),
        event("failed", "summary failed"),
    ]);
    let all = steps(&s);
    assert_eq!(all[0].status, StepStatus::Unfinished);
    assert_eq!(all[1].status, StepStatus::Done);
    assert_eq!(all[2].status, StepStatus::Interrupted);
    assert_eq!(all[3].status, StepStatus::Interrupted);
    assert_eq!(all[4].kind, StepKind::Compaction);
    assert_eq!(all[4].status, StepStatus::Failed);
    assert_eq!(s.parts(4, true).unwrap()[0].text, "summary failed");
}

#[test]
fn reasoning_duration_requires_start_and_end() {
    let (_f, s) = read_parts(&[
        json!({"type":"reasoning","text":"thought","time":{"start":20,"end":40}}),
        json!({"type":"reasoning","text":"still thinking","time":{"start":41}}),
    ]);
    let all = steps(&s);
    assert_eq!(all[0].duration, Some(20));
    assert_eq!(all[1].duration, None);
}

#[test]
fn marked_tasks_stay_hidden_after_a_followup_even_with_a_saved_title() {
    let f = Fixture::new();
    let db = session(&f);
    let marked = format!("{}\nreview", layerglass_core::agents::MARKER);
    db.execute(
        "UPDATE part SET data=?1 WHERE session_id='main'",
        [json!({"type":"text","text":marked}).to_string()],
    )
    .unwrap();
    message(
        &db,
        2,
        json!({"role":"user"}),
        &[json!({"type":"text","text":"followup"})],
    );
    let (_, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "fork");
}

#[test]
fn details_use_measurements_from_this_session_and_fall_back_to_step_finish() {
    use layerglass_core::model::StepFact::*;
    let f = Fixture::new();
    let db = session(&f);
    db.execute_batch("CREATE TABLE tool_usage(session_id,tool_call_id,exit_code,duration_ms,truncated,output_bytes);
        INSERT INTO tool_usage VALUES('main','a',0,14,1,250),('fork','a',1,77,0,15);
        CREATE TABLE turn_usage(session_id,user_message_id,duration_ms);
        INSERT INTO turn_usage VALUES('main','main',34);
        CREATE TABLE model_usage(session_id,assistant_message_id,model_id,provider_id,input_tokens,output_tokens,reasoning_tokens,cache_read_input_tokens,cache_creation_input_tokens,status,started_at);
        INSERT INTO model_usage VALUES('main','msg_2','old','provider',12,6,3,5,2,'completed',20);").unwrap();
    message(
        &db,
        2,
        json!({"role":"assistant"}),
        &[
            json!({"type":"tool","callID":"a","tool":"Bash","state":{"status":"completed","input":{"command":"run","description":"build","cwd":"src","timeout":90,"run_in_background":true}}}),
            json!({"type":"tool","tool":"mcp__docs__search","state":{"status":"completed"}}),
            json!({"type":"compaction","compactBoundary":{"trigger":"auto","preCompactTokenCount":90,"postCompactTokenCount":20}}),
            json!({"type":"retry","attempt":2,"error":{"name":"retry"}}),
            json!({"type":"step-finish","tokens":{"input":12,"output":6},"cost":0.01}),
            json!({"type":"timeline","timelineType":"session_fork","timelineText":"fork"}),
            json!({"type":"tool","tool":"Agent","state":{"status":"completed","input":{"subagent_type":"plan","model":"m","run_in_background":true}}}),
        ],
    );
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let s = open(&list, &rows.iter().find(|v| v.title == "main").unwrap().id);
    let all = steps(&s);
    assert_eq!((all[0].exit_code, all[0].duration), (Some(0), Some(14)));
    let facts = s.previews(&[0, 1, 2, 3]);
    for f in [
        Purpose {
            text: "build".into(),
        },
        Folder { path: "src".into() },
        TimeLimit { ms: 90 },
        Background,
        Truncated,
        Size { bytes: 250 },
    ] {
        assert!(facts[0].facts.contains(&f));
    }
    assert_eq!(
        facts[1].facts,
        [Server {
            name: "docs".into()
        }]
    );
    assert_eq!(
        facts[2].facts,
        [
            Context {
                before: 90,
                after: Some(20)
            },
            Automatic { on: true }
        ]
    );
    assert_eq!(
        facts[3].facts,
        [Retry {
            attempt: 2,
            limit: None
        }]
    );
    assert_eq!(all[4].kind, StepKind::Notice);
    assert_eq!(
        s.details(5).unwrap().facts,
        [
            Agent {
                name: "plan".into()
            },
            Model { name: "m".into() },
            Background
        ]
    );
    let i = s.info();
    assert_eq!(i.working, Some(34));
    assert_eq!(i.provider.as_deref(), Some("provider"));
    assert_eq!(i.tokens, s.turns()[0].tokens);
    assert_eq!(i.tokens, i.models[0].tokens);
    assert_eq!(i.tokens.unwrap().input, 7);
    assert_eq!(i.cost, Some(10000));
    assert_eq!(i.context.unwrap().used, 18);
    let (_f, fallback) =
        read_parts(&[json!({"type":"step-finish","tokens":{"input":7,"output":3}})]);
    assert_eq!(fallback.info().tokens.unwrap().input, 7);
}

#[test]
fn the_list_shows_the_latest_model_and_branch() {
    let f = Fixture::new();
    let db = session(&f);
    let user = json!({"role":"user","modelSelection":{"modelId":"new"},"contextSnapshot":{"envInfo":{"gitBranch":"feature"}}});
    message(&db, 2, user, &[json!({"type":"text","text":"Try again"})]);
    for n in 3..260 {
        message(&db, n, json!({"role":"assistant","modelId":"newer"}), &[]);
    }
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let row = rows.iter().find(|row| row.title == "main").unwrap();
    let read = open(&list, &row.id).summary();
    for row in [row, &read] {
        assert_eq!(row.model.as_deref(), Some("newer"));
        assert_eq!(row.branch.as_deref(), Some("feature"));
    }
}

#[test]
fn a_row_rewritten_in_place_changes_only_its_own_step() {
    let f = Fixture::new();
    let db = session(&f);
    let tool = |id: &str, output: &str| json!({"type":"tool","callID":id,"tool":"Bash","state":{"status":"completed","input":{"command":id},"output":output}});
    message(
        &db,
        2,
        json!({"role":"assistant"}),
        &[tool("build", "old"), tool("test", "ok")],
    );
    let (list, rows) = timeline::list(&f, "ZCode", Arc::new(Copies::default()));
    let id = &rows.iter().find(|row| row.title == "main").unwrap().id;
    let mut s = open(&list, id);
    let before = steps(&s);
    db.execute(
        "UPDATE part SET time_updated=20,data=?1 WHERE message_id='msg_2' AND sequence=0",
        [tool("build", "new").to_string()],
    )
    .unwrap();
    s.read(&|| false).unwrap();
    let after = steps(&s);
    assert_ne!(before[0].revision, after[0].revision);
    assert_eq!(before[1], after[1]);
    assert_eq!(s.previews(&[after[0].number])[0].line, "new");
}
