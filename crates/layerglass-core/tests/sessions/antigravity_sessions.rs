#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use crate::copies::Copies;
use crate::fixtures::Fixture;
use crate::matches::search;
use crate::timeline::{self, lines, open, steps};
use layerglass_core::model::{Speaker, StepKind, StepStatus};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering};

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    let db =
        Connection::open(f.home(".gemini/antigravity-cli/conversation_summaries.db", "")).unwrap();
    db.execute_batch("CREATE TABLE conversation_summaries(conversation_id TEXT,title TEXT,workspace_uris TEXT,parent_conversation_id TEXT)").unwrap();
    let workspace = format!("file://{}/shop%20demo", f.roots.home.display());
    for (id, parent) in [
        ("main", None),
        ("agent", Some("main")),
        ("review", None),
        ("../bad", None),
    ] {
        db.execute(
            "INSERT INTO conversation_summaries VALUES(?1,?1,?2,?3)",
            params![id, json!([workspace]).to_string(), parent],
        )
        .unwrap();
    }
    f.home(
        &log("review", false),
        &lines(&[input(layerglass_core::agents::MARKER)]),
    );
    f.home(&log("agent", false), &lines(&[input("subtask")]));
    f
}

fn log(id: &str, full: bool) -> String {
    let suffix = if full { "_full" } else { "" };
    format!(".gemini/antigravity-cli/brain/{id}/.system_generated/logs/transcript{suffix}.jsonl")
}

fn input(text: &str) -> Value {
    json!({"type":"USER_INPUT","source":"USER_EXPLICIT","created_at":"2026-10-12T05:00:00Z","content":format!("<USER_REQUEST>{text}</USER_REQUEST>\nEnvironment information")})
}

#[test]
fn summary_database_locates_files_and_is_released_before_opening() {
    let f = fixture();
    f.home(&log("main", false), &lines(&[input("truncated input")]));
    f.home(&log("main",true),&lines(&[
        input("full input"),
        json!({"type":"PLANNER_RESPONSE","source":"MODEL","thinking":"reasoning","model":"a","input_tokens":8,"cache_read_tokens":3,"output_tokens":7,"content":"answer","tool_calls":[{"name":"ask_question","args":{}}]}),
        json!({"type":"ASK_QUESTION","status":"DONE"}),
        input("yes"),
        json!({"type":"SYSTEM","content":"automatic"}),
        json!({"type":"USER_INPUT","source":"AGENT","content":"agent"}),
        json!({"type":"CONVERSATION_HISTORY","content":"summary"}),
        json!({"type":"PLANNER_RESPONSE","model":"b","status":"CANCELED"}),
        json!({"type":"ERROR_MESSAGE","error":"failure"})
    ]));
    let copies = Arc::new(Copies::default());
    let (list, rows) = timeline::list(&f, "Antigravity CLI", copies.clone());
    assert_eq!(rows.len(), 1);
    assert!(!copies.1.lock().unwrap()[0].exists());
    let s = open(&list, &rows[0].id);
    assert_eq!(s.folder(), Some(f.path("shop demo").as_path()));
    assert_eq!(s.words(0).unwrap(), "full input");
    assert_eq!(
        s.turns().iter().map(|t| t.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Answer,
            Speaker::Automatic,
            Speaker::Agent
        ]
    );
    assert_eq!(s.parts(0, true).unwrap()[0].text, "reasoning");
    assert_eq!(search(&s, "answer")[0].steps, [1]);
    assert_eq!(steps(&s)[3].kind, StepKind::Compaction);
    assert_eq!(steps(&s)[4].kind, StepKind::ModelChange);
    assert_eq!(s.info().interruptions, 1);
    let usage = s.info().tokens.unwrap();
    assert_eq!((usage.input, usage.cached, usage.output), (5, 3, 7));
    assert_eq!(s.parts(6, true).unwrap()[0].text, "failure");
    assert!(s.rules().is_empty());
    let child = &list.read_subagents(s.id(), &|| false)[0];
    assert_eq!(child.counts.unwrap().messages, 0);
    assert_eq!(copies.0.load(Ordering::Relaxed), 1);
}

#[test]
fn named_and_generic_results_resolve_calls_once() {
    let f = fixture();
    f.home(&log("main",false),&lines(&[
        input("edit"),
        json!({"type":"PLANNER_RESPONSE","tool_calls":[
            {"name":"run_command","args":{"CommandLine":"\"false\""}},
            {"name":"replace_file_content","args":{"TargetFile":"/a","TargetContent":"a","ReplacementContent":"b"}},
            {"name":"write_to_file","args":{"TargetFile":"/b"}}
        ]}),
        json!({"type":"REPLACE_FILE_CONTENT","status":"DONE"}),
        json!({"type":"GENERIC","status":"ERROR","content":"Exit code: 1\nfailed"}),
        json!({"type":"WRITE_TO_FILE","status":"DENIED"}),
        json!({"type":"NEW"})
    ]));
    let (list, rows) = timeline::list(&f, "Antigravity CLI", Arc::new(Copies::default()));
    let s = open(&list, &rows[0].id);
    let all = steps(&s);
    assert_eq!(all[0].title, "false");
    assert_eq!(all[0].status, StepStatus::Failed);
    assert_eq!(all[0].exit_code, Some(1));
    assert_eq!(s.parts(1, true).unwrap()[0].text, "-a\n+b\n");
    assert_eq!(s.files().len(), 1);
    assert_eq!(s.info().removed, 1);
    assert_eq!(all[2].status, StepStatus::Denied);
    assert_eq!(s.unknown()["NEW"], 1);
}

/// Argument, result, and exit code formats come from CLI 1.6.4 logs for a fictional project with a
/// mock model.
#[test]
fn current_tool_names_show_files_results_and_refusals() {
    let f = fixture();
    let at = "Created At: 2026-12-28T06:53:25Z\nCompleted At: 2026-12-28T06:53:25Z\n";
    let refused = "permission check failed for write_file \"/x\": Permission denied";
    f.home(&log("main",true),&lines(&[
        input("edit"),
        json!({"type":"PLANNER_RESPONSE","tool_calls":[
            {"name":"read_file","args":{"Path":"/a.md"}},
            {"name":"edit_file","args":{"Path":"/a.md","Target":"\"old\"","Replacement":"\"new\""}},
            {"name":"edit_file","args":{"Path":"/a.md","Edits":[{"Target":"one","Replacement":"two"},{"Target":"three","Replacement":""}]}},
            {"name":"write_file","args":{"Path":"/b.md","Content":"first line\nsecond line","Overwrite":true}},
            {"name":"write_file","args":{"Path":"/x","Content":"x"}},
            {"name":"invoke_subagent","args":{"Subagents":[]}},
            {"name":"run_command","args":{"CommandLine":"ls missing"}}
        ]}),
        json!({"type":"GENERIC","status":"DONE","content":format!("{at}Showing lines 1-1 of 1\nbody")}),
        json!({"type":"GENERIC","status":"DONE","content":format!("{at}ok")}),
        json!({"type":"GENERIC","status":"DONE","content":format!("{at}ok")}),
        json!({"type":"GENERIC","status":"DONE","content":format!("{at}ok")}),
        json!({"type":"GENERIC","status":"ERROR","error":refused,"content":format!("{at}Encountered error in step execution: {refused}")}),
        json!({"type":"GENERIC","status":"INVALID","error":"invalid arguments","content":format!("{at}Error invalid tool call: invalid arguments")}),
        json!({"type":"GENERIC","status":"DONE","exit_code":1,"content":format!("{at}Command exited with code 1.")}),
    ]));
    let (list, rows) = timeline::list(&f, "Antigravity CLI", Arc::new(Copies::default()));
    let s = open(&list, &rows[0].id);
    let all = steps(&s);
    let shown: Vec<_> = all.iter().map(|s| (s.kind, &*s.title, s.status)).collect();
    use StepKind::{Command, Edit, Read, Subagent};
    use StepStatus::{Denied, Done, Failed};
    assert_eq!(
        shown,
        [
            (Read, "/a.md", Done),
            (Edit, "/a.md", Done),
            (Edit, "/a.md", Done),
            (Edit, "/b.md", Done),
            (Edit, "/x", Denied),
            (Subagent, "invoke_subagent", Failed),
            (Command, "ls missing", Failed),
        ]
    );
    assert_eq!(all[6].exit_code, Some(1));
    let texts = |n| -> Vec<String> {
        let parts = s.parts(n, true).unwrap();
        parts.into_iter().map(|part| part.text).collect()
    };
    assert_eq!(texts(0)[1], "Showing lines 1-1 of 1\nbody");
    assert_eq!(texts(1), ["-\"old\"\n+\"new\"\n", "ok"]);
    assert_eq!(texts(2), ["-one\n+two\n", "-three\n", "ok"]);
    assert_eq!(texts(3)[0], "+first line\n+second line\n");
    assert_eq!(texts(4).len(), 2);
    assert_eq!(
        (s.files().len(), s.info().added, s.info().removed),
        (2, 4, 3)
    );
}

#[test]
fn a_changed_catalog_rechecks_the_folder_before_reusing_the_log() {
    let f = fixture();
    f.home(&log("main", false), &lines(&[input("original input")]));
    let copies = Arc::new(Copies::default());
    let (list, rows) = timeline::list(&f, "Antigravity CLI", copies.clone());
    let mut s = open(&list, &rows[0].id);
    let db = Connection::open(f.path(".gemini/antigravity-cli/conversation_summaries.db")).unwrap();
    db.execute(
        "UPDATE conversation_summaries SET title='new' WHERE conversation_id='agent'",
        [],
    )
    .unwrap();
    s.read(&|| false).unwrap();
    s.read(&|| false).unwrap();
    assert_eq!(copies.0.load(Ordering::Relaxed), 2);
    db.execute(
        "UPDATE conversation_summaries SET workspace_uris='[]' WHERE conversation_id='main'",
        [],
    )
    .unwrap();
    assert!(matches!(
        s.read(&|| false),
        Err(layerglass_core::SessionError::SessionGone)
    ));
}

#[test]
fn encoded_arguments_report_purpose_and_role_but_no_invented_limits() {
    use layerglass_core::model::{StepFact::*, UsedKind};
    let f = fixture();
    f.home(&log("main",false),&lines(&[input("go"),
        json!({"type":"PLANNER_RESPONSE","model":"a","input_tokens":7,"cache_read_tokens":3,"output_tokens":4,"tool_calls":[
            {"name":"run_command","args":{"CommandLine":"build","Cwd":"src","IsDaemon":"true","WaitMsBeforeAsync":300,"toolSummary":"\"compile\""}},
            {"name":"invoke_subagent","args":{"Subagents":[{"TypeName":"check"},{"TypeName":"build"}]}},
            {"name":"call_mcp_tool","args":{"ServerName":"docs","ToolName":"query"}}
        ]}),
        json!({"type":"RUN_COMMAND","status":"DONE","exit_code":0,"content":"done"})
    ]));
    let (list, rows) = timeline::list(&f, "Antigravity CLI", Arc::new(Copies::default()));
    let s = open(&list, &rows[0].id);
    assert_eq!(
        s.details(0).unwrap().facts,
        [
            Purpose {
                text: "compile".into()
            },
            Folder { path: "src".into() },
            Background
        ]
    );
    assert_eq!(
        s.details(1).unwrap().facts,
        [
            Agent {
                name: "check".into()
            },
            Agent {
                name: "build".into()
            }
        ]
    );
    let i = s.info();
    assert_eq!(i.context.unwrap().used, 11);
    assert_eq!(i.models[0].tokens, i.tokens);
    assert_eq!(i.tokens, s.turns()[0].tokens);
    assert_eq!(
        s.details(2).unwrap().facts,
        [Server {
            name: "docs".into()
        }]
    );
    assert_eq!(
        i.used
            .iter()
            .filter(|u| u.kind == UsedKind::Subagent)
            .count(),
        2
    );
}
