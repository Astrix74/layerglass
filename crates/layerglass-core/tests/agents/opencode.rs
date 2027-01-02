#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

fn agent(f: &Fixture) -> Agent {
    f.home(".config/opencode/opencode.json", "{}");
    executable(f.home(".opencode/bin/opencode", ""));
    let s = scan(&f.roots);
    s.agent(&setup(&s, ToolId { code: 3 }).id, None).unwrap()
}

#[test]
fn uses_private_server_denies_plugins_and_only_allows_edits_during_changes() {
    let f = Fixture::new();
    let mut agent = agent(&f);
    for kind in [TaskKind::Review, TaskKind::Change] {
        let opts = launch(&agent, kind, &[f.path("extra")]);
        assert_eq!(
            opts.arguments,
            [
                "--standalone",
                "run",
                "--format",
                "json",
                "--agent",
                "layerglass"
            ]
            .map(Argument::from)
        );
        assert!(opts.prompt_on_stdin);
        assert!(opts.remove_environment.contains(&"OPENCODE_CONFIG_DIR"));
        let vars: std::collections::HashMap<_, _> = opts.environment.into_iter().collect();
        assert_eq!(
            vars.contains_key("OPENCODE_CONFIG_DIR"),
            !agent.default_home
        );
        let config: serde_json::Value =
            serde_json::from_str(vars["OPENCODE_CONFIG_CONTENT"].to_str().unwrap()).unwrap();
        let permissions = &config["agent"]["layerglass"]["permission"];
        assert_eq!(permissions["*"], "deny");
        assert_eq!(permissions["read"], "allow");
        assert_eq!(permissions["edit"] == "allow", kind == TaskKind::Change);
        assert_eq!(permissions["write"] == "allow", kind == TaskKind::Change);
        assert_eq!(
            permissions["external_directory"][format!("{}/*", f.path("extra").display())],
            "allow"
        );
        for (i, key) in ["mcp.use", "plugin.use"].iter().enumerate() {
            assert_eq!(
                config["policies"][i],
                serde_json::json!({"action":key,"resource":"*","effect":"deny"})
            );
        }
        agent.default_home = false;
    }
}

#[test]
fn ignores_failed_calls_and_requires_a_completed_final_step() {
    let f = Fixture::new();
    let agent = agent(&f);
    let mut r = agent.command.reader(TaskKind::Change);
    assert!(r.line(r#"{"type":"tool_use","part":{"tool":"write","state":{"status":"error","input":{"path":"refused"}}}}"#).is_none());
    let p=r.line(r#"{"type":"tool_use","part":{"tool":"edit","state":{"status":"completed","input":{"path":"AGENTS.md"}}}}"#).unwrap();
    assert_eq!(p.kind, StepKind::Edit);
    assert_eq!(p.edited, [PathBuf::from("AGENTS.md")]);
    r.line(r#"{"type":"text","part":{"text":"interim"}}"#);
    r.line(r#"{"type":"step_finish","part":{"reason":"tool-calls"}}"#);
    r.line(r#"{"type":"step_start"}"#);
    r.line(r#"{"type":"text","part":{"text":"done"}}"#);
    r.line(r#"{"type":"step_finish","part":{"reason":"stop"}}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, "done");
    for (event, expected) in [
        (
            r#"{"type":"error","error":{"type":"provider.auth","message":"forbidden"}}"#,
            FailureReason::SignedOut,
        ),
        (
            r#"{"type":"error","error":{"status":429,"message":"slow down"}}"#,
            FailureReason::LimitReached,
        ),
        (
            r#"{"type":"text","part":{"text":"partial"}}"#,
            FailureReason::Unreadable,
        ),
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        r.line(event);
        assert_eq!(r.finish(Some(0), "").unwrap_err().reason, expected);
    }
}

#[test]
fn desktop_selects_its_own_cli_from_resources_and_never_launches_the_application() {
    let f = Fixture::new();
    f.home(".config/opencode/opencode.json", "{}");
    f.system("Applications/OpenCode.app/Contents/Info.plist",r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>OpenCode</string></dict></plist>"#);
    executable(f.system("Applications/OpenCode.app/Contents/MacOS/OpenCode", ""));
    let cli = executable(f.system(
        "Applications/OpenCode.app/Contents/Resources/opencode-cli",
        "",
    ));
    let s = scan(&f.roots);
    let id = &setup(&s, ToolId { code: 3 }).id;
    assert_eq!(s.agent(id, None).unwrap().program, cli);
    fs::remove_file(cli).unwrap();
    assert!(s.agent(id, None).is_none());
}

#[test]
fn completed_patches_report_every_changed_file() {
    let f = Fixture::new();
    let mut r = agent(&f).command.reader(TaskKind::Change);
    for status in ["error", "denied", "completed"] {
        let event = serde_json::json!({"type":"tool_use","part":{"type":"tool","tool":"patch","state":{
            "status":status,"input":{"patchText":"example"},"metadata":{"metadata":{"files":[
                {"file":"AGENTS.md","status":"modified"},{"file":"README.md","status":"added"}
            ]}}
        }}});
        let step = r.line(&event.to_string());
        if status == "completed" {
            let step = step.unwrap();
            assert_eq!(step.kind, StepKind::Edit);
            assert_eq!(
                step.edited,
                [PathBuf::from("AGENTS.md"), PathBuf::from("README.md")]
            );
        } else {
            assert!(step.is_none());
        }
    }
}
