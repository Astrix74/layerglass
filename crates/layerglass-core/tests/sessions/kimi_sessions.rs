#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixture::no_database;
use crate::fixtures::Fixture;
use crate::matches::search;
use crate::timeline::{self, lines, open, steps};
use layerglass_core::model::{PartKind, Speaker, StepKind, StepStatus, TokenUse};
use serde_json::{Value, json};

fn save(f: &Fixture, id: &str, rows: &[Value]) {
    f.home(".kimi-code/config.toml", "model = 'sample'");
    let dir = format!(".kimi-code/sessions/p/{id}");
    f.home(
        &format!("{dir}/state.json"),
        &json!({"id":id,"cwd":f.path("demo"),"clientKind":"cli","title":"Experiment","updatedAt":1000})
            .to_string(),
    );
    f.home(&format!("{dir}/agents/main/wire.jsonl"), &lines(rows));
    f.home(&format!("{dir}/agents/agent-0/wire.jsonl"),&lines(&[
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"Subtask"}]}),
        json!({"type":"usage.record","usage":{"inputOther":40}})
    ]));
}

#[test]
fn origin_usage_and_child_ids_are_scoped_to_the_session() {
    let f = Fixture::new();
    let prompt = |value: &str| json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":value}]});
    save(&f, "skip", &[prompt(layerglass_core::agents::MARKER)]);
    save(
        &f,
        "show",
        &[
            json!({"type":"metadata","created_at":10}),
            json!({"type":"permission.set_mode","mode":"ask"}),
            json!({"type":"config.update","modelAlias":"a","thinkingEffort":"high"}),
            prompt("Take a look at this"),
            json!({"type":"context.append_message","message":{"role":"user","origin":{"kind":"user"},"content":[{"type":"text","text":"Take a look at this"}]}}),
            json!({"type":"agent.message.appended","message":{"message":{"role":"assistant","content":[{"type":"think","think":"Reasoning"},{"type":"text","text":"Reply"}]},"usage":{"inputOther":100}}}),
            json!({"type":"usage.record","usage":{"inputOther":2,"inputCacheCreation":3,"inputCacheRead":7,"output":9}}),
            json!({"type":"context.apply_compaction","summary":"Brief summary"}),
            json!({"type":"config.update","modelAlias":"b"}),
            json!({"type":"subagent.spawned","subagentId":"agent-0","subagentName":"Test"}),
            json!({"type":"turn.steer","origin":{"kind":"user"},"input":[{"type":"text","text":"Interjection"}]}),
            json!({"type":"interaction.resolved","response":{"answers":{"q":"I agree"}}}),
            json!({"type":"context.append_message","message":{"role":"user","origin":{"kind":"task"},"content":[{"type":"text","text":"Task message"}]}}),
            json!({"type":"context.append_message","message":{"role":"user","origin":{"kind":"hook_result"},"content":[{"type":"text","text":"Automatic"}]}}),
            json!({"type":"turn.cancel"}),
            json!({"type":"turn.ended","reason":"cancelled"}),
            json!({"type":"turn.step.retrying","errorMessage":"Timed out"}),
            json!({"type":"future"}),
        ],
    );
    let (list, rows) = timeline::list(&f, "Kimi Code", no_database());
    assert_eq!(rows.len(), 1);
    let s = open(&list, &rows[0].id);
    assert_eq!(s.info().native_id, "show");
    assert_eq!(s.info().opened_from.as_deref(), Some("cli"));
    assert_eq!(
        s.info()
            .models
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(s.info().permissions, ["ask"]);
    assert_eq!(s.info().efforts, ["high"]);
    assert_eq!(
        s.info().tokens,
        Some(TokenUse {
            input: 5,
            cached: 7,
            output: 9,
            thinking: None
        })
    );
    assert_eq!(s.info().interruptions, 1);
    assert_eq!(s.unknown()["future"], 1);
    assert_eq!(
        s.turns().iter().map(|t| t.speaker).collect::<Vec<_>>(),
        [
            Speaker::User,
            Speaker::Interjection,
            Speaker::Answer,
            Speaker::Agent,
            Speaker::Automatic
        ]
    );
    assert_eq!(s.words(2).unwrap(), "I agree");
    assert_eq!(s.parts(0, true).unwrap()[0].text, "Reasoning");
    assert_eq!(s.parts(2, true).unwrap()[0].text, "Brief summary");
    assert_eq!(search(&s, "Reply")[0].steps, [1]);
    let events = steps(&s);
    assert_eq!(events[3].kind, StepKind::ModelChange);
    assert_eq!(events.last().unwrap().kind, StepKind::ServiceError);
    let child = open(&list, events[4].subagent.as_ref().unwrap());
    assert_eq!(child.info().tokens.unwrap().input, 40);
    assert_eq!(child.counts().messages, 0);
    assert!(s.rules().is_empty());
}

#[test]
fn wire_calls_use_their_own_result_and_approval() {
    let f = Fixture::new();
    save(
        &f,
        "a",
        &[
            json!({"type":"agent.input.submitted","origin":{"kind":"user"},"message":{"role":"user","content":[{"type":"text","text":"Edit"}]}}),
            json!({"type":"context.append_message","time":11,"message":{"role":"assistant","toolCalls":[
                {"id":"a","name":"Edit","arguments":r#"{"path":"a","old_string":"aa","new_string":"bb"}"#},
                {"id":"b","name":"Bash","arguments":{"command":"false"}},
                {"id":"c","name":"Write","arguments":{"path":"b","content":"Failed"}}
            ]}}),
            json!({"type":"interaction.request","id":"q","tags":{"toolCallId":"c"}}),
            json!({"type":"interaction.resolved","id":"q","response":{"decision":"rejected","feedback":"Don't write the file"}}),
            json!({"type":"context.append_message","time":22,"message":{"role":"tool","toolCallId":"b","isError":true,"note":"Command failed with exit code: 1.","content":[{"type":"text","text":"Error"}]}}),
            json!({"type":"context.append_message","message":{"role":"tool","toolCallId":"a","content":[]}}),
        ],
    );
    let (list, rows) = timeline::list(&f, "Kimi Code", no_database());
    let s = open(&list, &rows[0].id);
    let all = steps(&s);
    assert_eq!(s.files().len(), 1);
    assert_eq!(s.files()[0].added, 1);
    assert_eq!(s.parts(0, true).unwrap()[0].kind, PartKind::Diff);
    assert_eq!(s.parts(0, true).unwrap()[0].text, "-aa\n+bb\n");
    assert_eq!(all[1].exit_code, Some(1));
    assert_eq!(all[1].status, StepStatus::Failed);
    assert_eq!(all[1].duration, Some(11));
    assert_eq!(s.parts(1, true).unwrap()[1].text, "Error");
    assert_eq!(all[2].status, StepStatus::Denied);
    assert_eq!(s.words(1).unwrap(), "Don't write the file");
}

#[test]
fn moving_a_session_in_the_state_file_invalidates_the_old_list() {
    let f = Fixture::new();
    save(
        &f,
        "main",
        &[
            json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"Original input"}]}),
        ],
    );
    let (list, rows) = timeline::list(&f, "Kimi Code", no_database());
    let mut s = open(&list, &rows[0].id);
    for (id, folder) in [("other", "demo"), ("main", "elsewhere")] {
        f.home(
            ".kimi-code/sessions/p/main/state.json",
            &json!({"id":id,"cwd":f.path(folder)}).to_string(),
        );
        assert!(matches!(
            s.read(&|| false),
            Err(layerglass_core::SessionError::SessionGone)
        ));
    }
}

fn read(f: &Fixture, records: &[Value]) -> layerglass_core::Session {
    save(f, "show", records);
    let (list, rows) = timeline::list(f, "Kimi Code", no_database());
    open(&list, &rows[0].id)
}

#[test]
fn queued_inputs_match_each_context_message_once() {
    let f = Fixture::new();
    let content = |id: &str| json!([{"type":"text","text":id}]);
    let steer = |id: &str| json!({"type":"turn.steer","turnId":1,"messageId":id,"origin":{"kind":"user"},"input":content(id)});
    let append = |id: &str| json!({"type":"context.append_message","message":{"id":id,"role":"user","origin":{"kind":"user"},"content":content(id)}});
    let s = read(
        &f,
        &[
            json!({"type":"turn.prompt","turnId":1,"promptId":"p","origin":{"kind":"user"},"input":content("p")}),
            append("p"),
            steer("a"),
            steer("b"),
            append("a"),
            append("b"),
            append("a"),
        ],
    );
    let turns = s.turns();
    assert_eq!(
        turns
            .iter()
            .map(|t| (t.speaker, t.text.as_str()))
            .collect::<Vec<_>>(),
        [
            (Speaker::User, "p"),
            (Speaker::Interjection, "a"),
            (Speaker::Interjection, "b"),
            (Speaker::User, "a")
        ]
    );
}

fn prompt_event() -> Value {
    json!({"agentId":"main","type":"turn.prompt","turnId":1,"origin":{"kind":"user"},"input":[{"type":"text","text":"example"}]})
}

#[test]
fn refusal_finishes_the_requested_call() {
    let f = Fixture::new();
    let s = read(
        &f,
        &[
            prompt_event(),
            json!({"agentId":"main","type":"context.append_message","message":{"role":"assistant","toolCalls":[{"id":"op","name":"Write","arguments":{"path":"a","content":"one"}}]}}),
            json!({"agentId":"main","type":"interaction.request","kind":"approval","id":"q","toolCallId":"op","request":{"toolCallId":"op","toolName":"Write","action":"write","display":{}}}),
            json!({"agentId":"main","type":"interaction.resolved","id":"q","response":{"decision":"rejected","feedback":"do not write"}}),
        ],
    );
    assert_eq!(s.words(1).unwrap(), "do not write");
    assert_eq!(steps(&s)[0].status, StepStatus::Denied);
}

#[test]
fn failed_turn_shows_the_provider_message() {
    let f = Fixture::new();
    let s = read(
        &f,
        &[
            prompt_event(),
            json!({"agentId":"main","turnId":1,"type":"turn.ended","reason":"failed","error":{"code":"example","message":"provider unavailable","retryable":false}}),
        ],
    );
    let step = &steps(&s)[0];
    assert_eq!(step.kind, StepKind::ServiceError);
    assert_eq!(step.title, "provider unavailable");
    assert!(
        s.parts(step.number, true)
            .unwrap()
            .iter()
            .any(|p| p.text.contains("provider unavailable"))
    );
}

#[test]
fn wire_and_persistent_events_share_calls_usage_and_background_results() {
    use layerglass_core::model::{StepFact::*, UsedKind};
    let f = Fixture::new();
    let envelope = |v: Value| json!({"type":"envelope","payload":v});
    let usage = json!({"inputOther":2,"inputCacheCreation":4,"inputCacheRead":3,"output":5});
    let s = read(
        &f,
        &[
            json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"go"}]}),
            envelope(
                json!({"type":"tool.call.started","name":"Bash","toolCallId":"x","description":"run","display":{"command":"test","cwd":f.path("demo/src")}}),
            ),
            envelope(
                json!({"type":"tool.result","toolCallId":"x","output":"complete","isError":false}),
            ),
            envelope(
                json!({"type":"task.started","info":{"taskId":"a","parentToolCallId":"x","command":"test","startedAt":20,"timeoutMs":900,"detached":true,"status":"running"}}),
            ),
            envelope(
                json!({"type":"task.terminated","info":{"taskId":"a","startedAt":20,"endedAt":27,"exitCode":0,"status":"completed"}}),
            ),
            envelope(json!({"type":"turn.step.completed","model":"one","usage":usage})),
            json!({"type":"usage.record","usage":usage}),
            json!({"type":"mcp.server_failed","serverName":"docs","error":"API_KEY=hidden_example"}),
            json!({"type":"mcp.server_failed","serverName":"later","error":"error"}),
            json!({"type":"mcp.tools_discovered","serverName":"later"}),
            envelope(
                json!({"type":"turn.step.retrying","failedAttempt":2,"nextAttempt":3,"maxAttempts":5,"errorMessage":"retry"}),
            ),
            envelope(
                json!({"type":"subagent.spawned","subagentName":"plan","subagentId":"p","model":"two","runInBackground":true}),
            ),
            envelope(json!({"type":"subagent.completed","subagentId":"p","usage":usage})),
            json!({"type":"context.append_message","message":{"role":"user","origin":{"kind":"hook_result","event":"Stop","blocked":true},"content":"stop"}}),
            envelope(json!({"type":"turn.ended","durationMs":40})),
        ],
    );
    let all = steps(&s);
    let info = s.info();
    assert_eq!(all.len(), 4);
    assert_eq!((all[0].duration, all[0].exit_code), (Some(7), Some(0)));
    assert_eq!(s.previews(&[0])[0].line, "complete");
    let facts = s.details(0).unwrap().facts;
    for f in [
        Purpose { text: "run".into() },
        TimeLimit { ms: 900 },
        Folder { path: "src".into() },
        Background,
    ] {
        assert!(facts.contains(&f));
    }
    assert_eq!(
        s.details(1).unwrap().facts,
        [Retry {
            attempt: 2,
            limit: Some(5)
        }]
    );
    let facts = s.details(2).unwrap().facts;
    for f in [
        Agent {
            name: "plan".into(),
        },
        Model { name: "two".into() },
        Background,
        Tokens { count: 14 },
    ] {
        assert!(facts.contains(&f));
    }
    assert_eq!(s.details(3).unwrap().hooks[0].status, StepStatus::Denied);
    assert_eq!(info.working, Some(40));
    assert_eq!(info.context.unwrap().used, 14);
    assert_eq!(s.turns()[0].tokens, info.tokens);
    assert_eq!(info.models[0].tokens, info.tokens);
    assert_eq!(info.tokens.unwrap().output, 5);
    assert!(
        info.used
            .iter()
            .any(|i| i.kind == UsedKind::Subagent && i.name == "plan")
    );
    assert_eq!(info.servers.len(), 1);
    assert!(!info.servers[0].detail.contains("hidden_example"));
    assert!(
        !s.review_steps(0)
            .iter()
            .any(|s| s.kind == StepKind::Command)
    );
}

#[test]
fn explicit_task_timeout_and_server_calls_keep_their_details() {
    use layerglass_core::model::StepFact::*;
    let f = Fixture::new();
    let s = read(
        &f,
        &[
            json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"check"}]}),
            json!({"type":"tool.call.started","payload":{"toolCallId":"c","name":"Bash","args":{"command":"check"}}}),
            json!({"type":"task.terminated","info":{"parentToolCallId":"c","status":"timed_out","timeoutMs":35}}),
            json!({"type":"tool.call.started","payload":{"toolCallId":"m","name":"mcp__docs__find"}}),
            json!({"type":"tool.result","payload":{"toolCallId":"m","output":{"content":"document"},"isError":false}}),
        ],
    );
    assert_eq!(
        s.details(0).unwrap().facts,
        [TimedOut, TimeLimit { ms: 35 }]
    );
    let p = s.previews(&[1]);
    assert_eq!(
        p[0].facts,
        [Server {
            name: "docs".into()
        }]
    );
    assert_eq!(p[0].line, "document");
}

#[test]
fn a_cancelled_turn_counts_its_recorded_time_once() {
    let f = Fixture::new();
    let prompt = |kind: &str, value: &str, time: u64| json!({"type":kind,"time":time,"origin":{"kind":"user"},"input":[{"type":"text","text":value}]});
    let reply = |time: u64| json!({"type":"context.append_message","time":time,"message":{"role":"assistant","content":[{"type":"text","text":"Reply"}],"toolCalls":[]}});
    save(
        &f,
        "one",
        &[
            prompt("turn.prompt", "Question", 1_000),
            reply(21_000),
            prompt("turn.steer", "Interjection", 31_000),
            reply(51_000),
            json!({"type":"turn.cancel","time":60_000}),
            json!({"type":"turn.ended","time":61_000,"reason":"cancelled","durationMs":60_000}),
        ],
    );
    let (list, rows) = timeline::list(&f, "Kimi Code", no_database());
    let s = open(&list, &rows[0].id);
    assert_eq!(s.info().working, Some(60_000));
    let groups: Vec<_> = s.turns().iter().map(|t| t.duration.unwrap()).collect();
    assert_eq!(groups.iter().sum::<u64>(), 60_000);
    assert!(groups[0] > 0, "{groups:?}");
}
