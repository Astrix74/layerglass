#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

fn agent(f: &Fixture) -> Agent {
    f.home(
        ".openclaw/openclaw.json",
        r#"{mcp:{servers:{"local.docs":{command:"example"}}}}"#,
    );
    executable(f.home(".local/bin/openclaw", ""));
    let s = scan(&f.roots);
    s.agent(&setup(&s, ToolId { code: 6 }).id, None).unwrap()
}

#[test]
fn ephemeral_exec_uses_the_selected_profile_and_limited_tools() {
    let f = Fixture::new();
    let mut agent = agent(&f);
    for kind in [TaskKind::Review, TaskKind::Change] {
        let opts = launch(&agent, kind, &[]);
        assert_eq!(
            &opts.arguments[..3],
            &["agent".into(), "exec".into(), "--json".into()]
        );
        assert!(opts.prompt_on_stdin);
        assert_eq!(arg(&opts, "--message-file"), &"-".into());
        assert_eq!(opts.environment.is_empty(), agent.default_home);
        let Argument::Text(config) = arg(&opts, "--config-override") else {
            panic!()
        };
        let config: serde_json::Value = serde_json::from_str(config.to_str().unwrap()).unwrap();
        assert_eq!(config["hooks"]["internal"]["enabled"], false);
        assert_eq!(config["plugins"]["enabled"], false);
        assert_eq!(config["mcp"], serde_json::json!({"servers":null}));
        assert_eq!(
            &opts.arguments[opts.arguments.len() - 2..],
            &[
                "--config-override".into(),
                r#"{"mcp":{"servers":{}}}"#.into()
            ]
        );
        assert_eq!(config["tools"]["toolSearch"], false);
        assert_eq!(config["tools"]["alsoAllow"], serde_json::json!([]));
        assert_eq!(config["tools"]["fs"]["workspaceOnly"], true);
        assert_eq!(
            config["tools"]["allow"],
            if kind == TaskKind::Review {
                serde_json::json!(["read"])
            } else {
                serde_json::json!(["read", "write", "edit", "apply_patch"])
            }
        );
        agent.default_home = false;
    }
}

#[test]
fn exec_summary_requires_success_and_never_invents_an_edited_path() {
    let f = Fixture::new();
    let agent = agent(&f);
    let mut r = agent.command.reader(TaskKind::Change);
    let p=r.line(r#"{"ok":true,"status":"ok","final":"done","toolSummary":{"calls":2,"tools":["read","write"]}}"#).unwrap();
    assert_eq!(p.kind, StepKind::Edit);
    assert!(p.edited.is_empty());
    assert_eq!(r.finish(Some(0), "").unwrap().text, "done");
    for (status, kind, expected) in [
        ("error", "auth", FailureReason::SignedOut),
        ("error", "rate_limit", FailureReason::LimitReached),
        ("timeout", "timeout", FailureReason::TimedOut),
        ("error", "provider", FailureReason::Other),
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        r.line(&serde_json::json!({"ok":false,"status":status,"final":"partial","error":{"kind":kind,"message":"failed"}}).to_string());
        assert_eq!(r.finish(Some(0), "").unwrap_err().reason, expected);
    }
}

#[test]
fn linked_rules_need_access_outside_the_workspace() {
    let f = Fixture::new();
    let agent = agent(&f);
    let target = f.home("dotfiles/AGENTS.md", "example");
    f.link(&target, ".openclaw/AGENTS.md");
    let opts = launch(
        &agent,
        TaskKind::Change,
        &[target.parent().unwrap().to_owned()],
    );
    let Argument::Text(config) = arg(&opts, "--config-override") else {
        panic!()
    };
    let config: serde_json::Value = serde_json::from_str(config.to_str().unwrap()).unwrap();
    assert_eq!(config["tools"]["fs"]["workspaceOnly"], false);
}

#[test]
fn indented_exec_summary_reports_the_tools_and_answer() {
    let f = Fixture::new();
    let agent = agent(&f);
    let mut reader = agent.command.reader(TaskKind::Review);
    let summary = serde_json::json!({
        "ok":true, "status":"ok", "final":"example", "toolSummary":{"tools":["read"]}
    });
    let steps: Vec<_> = serde_json::to_string_pretty(&summary)
        .unwrap()
        .lines()
        .filter_map(|line| reader.line(line))
        .collect();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].kind, StepKind::Read);
    assert_eq!(reader.finish(Some(0), "").unwrap().text, "example");
}
