#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Setup, ToolId};
use layerglass_core::{ReadScope, Scan, project_id, scan};
use std::fs;

fn setup(scan: &Scan, tool: ToolId) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .unwrap()
        .setups[0]
}

#[test]
fn a_project_requires_the_recorded_setup_and_a_live_local_directory() {
    let f = Fixture::new();
    let real = f.path("work");
    fs::create_dir(&real).unwrap();
    let alias = f.link(&real, "link");
    f.home(
        ".codex/config.toml",
        &format!("[projects.'{}']\ntrust_level='trusted'\n", alias.display()),
    );
    f.home(".claude/settings.json", "{}");
    let s = scan(&f.roots);
    let id = &setup(&s, ToolId::Codex).id;
    let key = project_id(&alias);
    assert_eq!(s.project_folder(id, &key), Some(real.clone()));
    assert_eq!(s.project_folder(id, &project_id(&real)), Some(real.clone()));
    assert!(
        s.project_folder(&setup(&s, ToolId::ClaudeCode).id, &key)
            .is_none()
    );
    assert!(s.project_folder("unknown", &key).is_none());
    assert!(s.project_folder(id, &real.to_string_lossy()).is_none());
    {
        let _scope = ReadScope::new(None);
        assert!(s.project_folder(id, &key).is_none());
    }
    fs::remove_dir(&real).unwrap();
    assert!(s.project_folder(id, &key).is_none());
}

#[path = "claude.rs"]
mod claude;
#[path = "clients.rs"]
mod clients;
#[path = "codex.rs"]
mod codex;

use layerglass_core::agents::{Agent, Argument, Launch, Task, TaskKind};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn executable(path: PathBuf) -> PathBuf {
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

fn installed(f: &Fixture, tool: ToolId) -> Agent {
    let (name, settings) = if tool == ToolId::ClaudeCode {
        ("claude", ".claude/settings.json")
    } else {
        ("codex", ".codex/config.toml")
    };
    executable(f.home(&format!(".local/bin/{name}"), "#!/bin/sh"));
    f.home(settings, if tool == ToolId::ClaudeCode { "{}" } else { "" });
    let s = scan(&f.roots);
    s.agent(&setup(&s, tool).id, None).unwrap()
}

fn launch(agent: &Agent, kind: TaskKind, also: &[PathBuf]) -> Launch {
    let task = Task {
        kind,
        folder: &agent.home,
        also,
    };
    let home = (!agent.default_home).then_some(agent.home.as_path());
    agent.command.launch(&task, home, &agent.servers)
}

fn arg<'a>(launch: &'a Launch, key: &str) -> &'a Argument {
    &launch
        .arguments
        .windows(2)
        .find(|a| a[0] == Argument::from(key))
        .unwrap()[1]
}

#[path = "kimi.rs"]
mod kimi;

#[path = "opencode.rs"]
mod opencode;

#[path = "zcode.rs"]
mod zcode;

#[path = "openclaw.rs"]
mod openclaw;

#[path = "antigravity.rs"]
mod antigravity;

#[test]
fn a_login_command_in_a_diagnostic_must_be_a_separate_word() {
    use layerglass_core::model::FailureReason;
    let f = Fixture::new();
    let a = installed(&f, ToolId::Codex);
    for (line, reason) in [
        ("Cannot open src/login/form.rs", FailureReason::Other),
        ("Missing /login.txt", FailureReason::Other),
        ("Missing ./login", FailureReason::Other),
        ("Try /login.", FailureReason::SignedOut),
        ("Run `/login` again", FailureReason::SignedOut),
        ("/login", FailureReason::SignedOut),
    ] {
        let reader = a.command.reader(TaskKind::Review);
        assert_eq!(
            reader.finish(Some(1), line).unwrap_err().reason,
            reason,
            "{line}"
        );
    }
}

#[test]
fn codex_login_is_a_command_only_for_codex_and_only_as_two_words() {
    use layerglass_core::model::FailureReason::{LimitReached, Other, SignedOut};
    let f = Fixture::new();
    for (tool, line, reason) in [
        (ToolId::ClaudeCode, "See codex login", Other),
        (
            ToolId::ClaudeCode,
            "quota exceeded in codex login-helper",
            LimitReached,
        ),
        (
            ToolId::Codex,
            "quota exceeded in codex login-helper",
            LimitReached,
        ),
        (ToolId::Codex, "see mycodex login", Other),
        (
            ToolId::Codex,
            "Run \x60codex login\x60.\nlast line",
            SignedOut,
        ),
        (ToolId::Codex, "Run “Codex  login”!", SignedOut),
    ] {
        let agent = installed(&f, tool);
        let reader = agent.command.reader(TaskKind::Review);
        assert_eq!(
            reader.finish(Some(1), line).unwrap_err().reason,
            reason,
            "{line}"
        );
    }
}

#[test]
fn codex_distinguishes_login_commands_from_prose_in_stderr_and_events() {
    use layerglass_core::model::FailureReason::{LimitReached, Other, SignedOut};
    let f = Fixture::new();
    let agent = installed(&f, ToolId::Codex);
    for (message, reason) in [
        (
            "quota exceeded for Codex. Login history is unavailable.",
            LimitReached,
        ),
        ("[Codex] Login history: quota exceeded", LimitReached),
        ("Run codex login again.", SignedOut),
        ("Run `codex login`; then retry.", SignedOut),
        ("quota exceeded in codex login-helper", LimitReached),
        ("quota exceeded for Codex login statistics", LimitReached),
        (
            "Quota exceeded. Run `codex login` to switch accounts.",
            LimitReached,
        ),
        (
            "Quota exceeded. Run codex login to switch accounts.",
            LimitReached,
        ),
        ("quota exceeded for Codex login tokens", LimitReached),
        ("See Codex login statistics", Other),
        ("Codex. Login history is unavailable.", Other),
        ("[Codex] Login history", Other),
        ("Run codex login-helper", Other),
        ("Run codex login.txt", Other),
        ("Run 'codex' 'login'", Other),
        ("codex login", SignedOut),
        ("Use codex login", SignedOut),
        ("Please re-run codex\tlogin.", SignedOut),
        ("Run 'codex login'.", SignedOut),
        ("Try “Codex  login”!", SignedOut),
    ] {
        let stderr = agent
            .command
            .reader(TaskKind::Review)
            .finish(Some(1), message)
            .unwrap_err()
            .reason;
        let events = [
            serde_json::json!({"type":"turn.failed","error":{"message":message}}),
            serde_json::json!({"type":"error","message":message}),
            serde_json::json!({"type":"item.completed","item":{"type":"error","message":message}}),
        ]
        .map(|line| {
            let mut reader = agent.command.reader(TaskKind::Review);
            reader.line(&line.to_string());
            reader.finish(Some(1), "").unwrap_err().reason
        });
        assert_eq!((stderr, events), (reason, [reason; 3]), "{message}");
    }
}
