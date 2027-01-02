#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};

#[test]
fn follows_native_launcher_and_recognizes_npm_and_brew_entries() {
    let f = Fixture::new();
    let cli = executable(f.home(
        ".local/share/claude/versions/bundles/demo/claude.app/Contents/MacOS/claude",
        "",
    ));
    let link = f.link(&cli, ".local/share/claude/versions/2.1.358");
    f.link(&link, ".local/bin/claude");
    f.home(".claude/settings.json", "{}");
    let s = scan(&f.roots);
    let agent = s.agent(&setup(&s, ToolId::ClaudeCode).id, None).unwrap();
    assert_eq!(agent.program, cli);
    for name in ["cli.js", "bin/claude.exe", "bin/claude", "claude"] {
        let path = executable(f.home(name, ""));
        assert_eq!(agent.command.program(&f.roots.home), Some(path.clone()));
        fs::remove_file(path).unwrap();
    }
    assert_eq!(agent.command.program(&f.roots.home), None);
}

#[test]
fn review_disallows_writes_and_default_login_has_no_directory_override() {
    let f = Fixture::new();
    let mut agent = installed(&f, ToolId::ClaudeCode);
    let extra = f.path("other dir");
    let review = launch(&agent, TaskKind::Review, std::slice::from_ref(&extra));
    assert!(review.prompt_on_stdin);
    assert!(review.environment.is_empty());
    assert_eq!(review.remove_environment, ["CLAUDE_CONFIG_DIR"]);
    assert_eq!(arg(&review, "--tools"), &"Read,Glob,Grep".into());
    assert_eq!(arg(&review, "--add-dir"), &Argument::Text(extra.into()));
    assert_eq!(arg(&review, "--permission-mode"), &"dontAsk".into());
    assert_eq!(arg(&review, "--json-schema"), &Argument::Schema);
    agent.default_home = false;
    let change = launch(&agent, TaskKind::Change, &[]);
    assert_eq!(
        change.environment,
        vec![("CLAUDE_CONFIG_DIR", agent.home.into())]
    );
    assert_eq!(arg(&change, "--tools"), &"Read,Glob,Grep,Edit,Write".into());
    assert_eq!(
        arg(&change, "--permission-mode"),
        &"bypassPermissions".into()
    );
    assert!(!change.arguments.contains(&Argument::Schema));
    for launch in [review, change] {
        for option in [
            "-p",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--strict-mcp-config",
            "mcp__*",
        ] {
            assert!(launch.arguments.contains(&option.into()));
        }
        let Argument::Text(settings) = arg(&launch, "--settings") else {
            panic!()
        };
        let settings: serde_json::Value = serde_json::from_str(settings.to_str().unwrap()).unwrap();
        assert_eq!(settings["disableAllHooks"], true);
        assert_eq!(
            settings["permissions"]["blockReadsOutsideWorkingDirectories"],
            true
        );
    }
}

#[test]
fn tracks_every_edit_and_prefers_structured_output() {
    let f = Fixture::new();
    let agent = installed(&f, ToolId::ClaudeCode);
    let mut r = agent.command.reader(TaskKind::Review);
    let step=r.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Grep","input":{"pattern":"demo"}}]}}"#).unwrap();
    assert_eq!(
        (step.kind, step.title),
        (StepKind::Search, "demo".to_owned())
    );
    let step=r.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"A"}}]}}"#).unwrap();
    assert_eq!(step.kind, StepKind::Read);
    r.line(r#"{"type":"result","subtype":"success","is_error":false,"result":"see response","structured_output":{"suggestions":[]}}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, r#"{"suggestions":[]}"#);

    let mut r = agent.command.reader(TaskKind::Change);
    let step=r.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"A"}},{"type":"tool_use","name":"Edit","input":{"file_path":"B"}},{"type":"tool_use","name":"Write","input":{"file_path":"/demo/C"}}]}}"#).unwrap();
    assert_eq!(step.kind, StepKind::Edit);
    assert_eq!(step.edited, [Path::new("B"), Path::new("/demo/C")]);
    r.line(r#"{"type":"result","subtype":"success","is_error":false,"result":"done"}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, "done");
}

#[test]
fn quota_login_and_service_failures_override_success_subtype_and_exit_code() {
    let f = Fixture::new();
    let agent = installed(&f, ToolId::ClaudeCode);
    for (line, reason) in [
        (
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"api_error_type":"rate_limit_error","result":"resets Monday"}"#,
            FailureReason::LimitReached,
        ),
        (
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#,
            FailureReason::SignedOut,
        ),
        (
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":503,"result":"Unavailable"}"#,
            FailureReason::Other,
        ),
        (
            r#"{"type":"result","subtype":"error_during_execution","errors":["service down"]}"#,
            FailureReason::Other,
        ),
        (
            r#"{"type":"result","subtype":"error_max_structured_output_retries"}"#,
            FailureReason::Unreadable,
        ),
        ("partial", FailureReason::Unreadable),
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        r.line(line);
        let failure = r.finish(Some(0), "").unwrap_err();
        assert_eq!(failure.reason, reason);
        if reason == FailureReason::LimitReached {
            assert_eq!(failure.detail, "resets Monday");
        }
    }
}

#[test]
fn generic_errors_keep_the_reported_authentication_or_quota_reason() {
    let f = Fixture::new();
    let a = installed(&f, ToolId::ClaudeCode);
    for (code, reason) in [
        ("authentication_failed", FailureReason::SignedOut),
        ("rate_limit_error", FailureReason::LimitReached),
    ] {
        let mut r = a.command.reader(TaskKind::Review);
        r.line(
            &serde_json::json!({"type":"assistant","error":code,
            "message":{"content":[{"type":"text","text":"specific explanation"}]}})
            .to_string(),
        );
        r.line(r#"{"type":"system","subtype":"api_error","error":{"message":"generic failure"}}"#);
        r.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Request failed"]}"#);
        let failure = r.finish(Some(1), "").unwrap_err();
        assert_eq!(failure.reason, reason);
        assert_eq!(failure.detail, "specific explanation");
    }
}
