#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

fn agent(f: &Fixture) -> Agent {
    f.home(".gemini/antigravity-cli/settings.json", "{}");
    executable(f.home(".local/bin/agy", ""));
    let s = scan(&f.roots);
    s.agent(&setup(&s, ToolId { code: 7 }).id, None).unwrap()
}

#[test]
fn streaming_user_message_overrides_auto_approval_and_limits_workspace_edits() {
    let f = Fixture::new();
    let agent = agent(&f);
    let prompt = "[Layerglass task]\n\"demo\"";
    let input = agent.command.encode_prompt(prompt);
    assert_eq!(input.lines().count(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&input).unwrap(),
        serde_json::json!({"event":"user","message":{"content":prompt}})
    );
    for kind in [TaskKind::Review, TaskKind::Change] {
        let opts = launch(&agent, kind, &[f.path("also")]);
        assert!(opts.prompt_on_stdin);
        assert_eq!(arg(&opts, "--input-format"), &"stream-json".into());
        assert_eq!(
            arg(&opts, "--add-dir"),
            &Argument::Text(f.path("also").into())
        );
        assert_eq!(
            opts.arguments.contains(&Argument::SchemaFile),
            kind == TaskKind::Review
        );
        let Argument::Text(settings) = arg(&opts, "--settings") else {
            panic!()
        };
        let v: serde_json::Value = serde_json::from_str(settings.to_str().unwrap()).unwrap();
        let deny = v["permissions"]["deny"].as_array().unwrap();
        for action in ["command(*)", "mcp(*)"] {
            assert!(deny.iter().any(|d| d == action));
        }
        assert_eq!(
            deny.iter().any(|d| d == "write_file(*)"),
            kind == TaskKind::Review
        );
        assert_eq!(v["agentMode"] == "accept-edits", kind == TaskKind::Change);
    }
}

#[test]
fn personal_places_outside_the_configuration_folder_are_listed_once_their_folder_exists() {
    let f = Fixture::new();
    let places = agent(&f).places;
    assert_eq!(places[0], "~/.gemini/GEMINI.md");
    assert!(places.contains(&"~/.gemini/config/skills/<name>/SKILL.md"));
    assert!(places.iter().all(|place| place.starts_with("~/.gemini/")));
    let f = Fixture::new();
    assert!(installed(&f, ToolId::Codex).places.is_empty());
    f.home(".agents/skills/check/SKILL.md", "");
    let codex = installed(&f, ToolId::Codex);
    assert_eq!(codex.places, ["~/.agents/skills/<name>/SKILL.md"]);
    assert!(installed(&f, ToolId::ClaudeCode).places.is_empty());
}

#[test]
fn completed_tools_and_structured_result_are_separate_events() {
    let f = Fixture::new();
    let agent = agent(&f);
    let mut r = agent.command.reader(TaskKind::Change);
    let step=r.line(r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"write_file","tool_info":{"parameters":{"FilePath":"demo.md"}}}}"#).unwrap();
    assert_eq!(step.kind, StepKind::Edit);
    assert_eq!(step.edited, [PathBuf::from("demo.md")]);
    r.line(r#"{"event":"result","result":{"status":"SUCCESS","structured_output":{"ok":true},"response":"fallback"}}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, r#"{"ok":true}"#);
    for (message, reason) in [
        ("not logged in", FailureReason::SignedOut),
        ("RESOURCE_EXHAUSTED", FailureReason::LimitReached),
        ("server unavailable", FailureReason::Other),
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        r.line(&serde_json::json!({"event":"result","result":{"status":"ERROR","response":"partial","error":message}}).to_string());
        assert_eq!(r.finish(Some(0), "").unwrap_err().reason, reason);
    }
}
