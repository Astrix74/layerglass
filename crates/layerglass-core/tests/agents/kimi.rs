#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

fn agent(f: &Fixture) -> Agent {
    f.home(".kimi-code/config.toml", "");
    executable(f.home(".kimi-code/bin/kimi", ""));
    let s = scan(&f.roots);
    s.agent(&setup(&s, ToolId { code: 5 }).id, None).unwrap()
}

#[test]
fn print_mode_only_grants_the_tools_for_this_task() {
    let f = Fixture::new();
    let mut agent = agent(&f);
    let package = f.path("npm");
    let entry = executable(f.home("npm/dist/main.mjs", ""));
    assert_eq!(
        agent
            .command
            .program(entry.parent().unwrap().parent().unwrap())
            .unwrap(),
        entry
    );
    assert!(agent.command.program(&package.join("absent")).is_none());
    for kind in [TaskKind::Review, TaskKind::Change] {
        let opts = launch(&agent, kind, &[f.path("extra")]);
        assert!(opts.prompt_on_stdin);
        assert_eq!(opts.remove_environment, ["KIMI_CODE_HOME"]);
        assert_eq!(!opts.environment.is_empty(), !agent.default_home);
        assert_eq!(
            arg(&opts, "--add-dir"),
            &Argument::Text(f.path("extra").into())
        );
        let Argument::File { text, .. } = arg(&opts, "--agent-file") else {
            panic!()
        };
        let tools = text.lines().find(|s| s.starts_with("tools:")).unwrap();
        assert_eq!(
            tools,
            if kind == TaskKind::Review {
                "tools: Read, Grep, Glob"
            } else {
                "tools: Read, Grep, Glob, Edit, Write"
            }
        );
        agent.default_home = false;
    }
}

#[test]
fn print_events_keep_all_edits_and_ignore_the_session_hint() {
    let f = Fixture::new();
    let mut r = agent(&f).command.reader(TaskKind::Change);
    let step=r.line(r#"{"role":"assistant","tool_calls":[{"function":{"name":"Read","arguments":"{\"path\":\"demo\"}"}},{"function":{"name":"Write","arguments":"{\"path\":\"a\"}"}},{"function":{"name":"Edit","arguments":"{\"path\":\"b\"}"}}]}"#).unwrap();
    assert_eq!(step.kind, StepKind::Edit);
    assert_eq!(step.edited, [PathBuf::from("a"), PathBuf::from("b")]);
    r.line(r#"{"role":"assistant","content":"done"}"#);
    r.line(r#"{"role":"meta","type":"session.resume_hint","content":"resume"}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, "done");
    let r = agent(&f).command.reader(TaskKind::Review);
    assert_eq!(
        r.finish(
            Some(1),
            "error: No model configured. Use /login\nSee log: demo"
        )
        .unwrap_err()
        .reason,
        FailureReason::SignedOut
    );
    let mut r = agent(&f).command.reader(TaskKind::Review);
    r.line(r#"{"type":"error","message":"quota exceeded"}"#);
    assert_eq!(
        r.finish(Some(0), "").unwrap_err().reason,
        FailureReason::LimitReached
    );
}

#[test]
fn only_printed_hook_notices_are_skipped_after_the_last_answer() {
    let f = Fixture::new();
    let agent = agent(&f);
    for answer in [
        r#"{"suggestions":[]}"#,
        "plain answer",
        "My hook\n\nexplanation",
        "Stop hook\nexplanation",
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        for text in [
            r#"{"early":true}"#,
            answer,
            "Stop hook\n\nA Stop hook failed to execute: example.",
            "UserPromptSubmit hook blocked\n\nexample",
        ] {
            r.line(&serde_json::json!({"role":"assistant","content":text}).to_string());
        }
        assert_eq!(r.finish(Some(0), "").unwrap().text, answer);
    }
}
