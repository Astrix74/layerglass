#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use layerglass_core::model::{FailureReason, StepKind};
use layerglass_core::{NoPreferences, scan_for_clients};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn selected_client_changes_the_program_and_never_falls_back_to_the_desktop_gui() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "");
    f.home(
        ".npm-global/lib/node_modules/@openai/codex/package.json",
        r#"{"name":"@openai/codex","version":"0.180.0"}"#,
    );
    let npm = executable(f.home(
        ".npm-global/lib/node_modules/@openai/codex/bin/codex.js",
        "",
    ));
    let cask = executable(f.system("opt/homebrew/Caskroom/codex/0.180.0/bin/codex", ""));
    let cellar = executable(f.system("usr/local/Cellar/codex/0.179.0/bin/codex", ""));
    f.system(
        "Applications/ChatGPT.app/Contents/Info.plist",
        r#"<?xml version="1.0"?><plist version="1.0"><dict>
    <key>CFBundleIdentifier</key><string>com.openai.codex</string>
    <key>CFBundleExecutable</key><string>ChatGPT</string>
    </dict></plist>"#,
    );
    executable(f.system("Applications/ChatGPT.app/Contents/MacOS/ChatGPT", ""));
    let bundled = executable(f.system(
        "Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
        "",
    ));
    let s = scan(&f.roots);
    let id = &setup(&s, ToolId::Codex).id;
    let clients = &s
        .installations()
        .iter()
        .find(|t| t.name == "Codex")
        .unwrap()
        .clients;
    assert_eq!(clients.len(), 4);
    assert_eq!(s.agent(id, None).unwrap().program, cask);
    for (channel, path) in [
        ("Cellar", cellar),
        ("node_modules", npm),
        ("ChatGPT.app", bundled),
    ] {
        let client = clients
            .iter()
            .find(|c| c.location.contains(channel))
            .unwrap();
        let selected = HashMap::from([(ToolId::Codex, client.id.clone())]);
        let snapshot = scan_for_clients(&f.roots, Arc::new(NoPreferences), None, &selected, |_| {});
        assert_eq!(snapshot.agent(id, None).unwrap().program, path);
        fs::remove_file(path).unwrap();
        assert_eq!(snapshot.agent(id, None).unwrap().program, cask);
    }
    assert!(s.agent("unregistered", None).is_none());
    {
        let _scope = ReadScope::new(None);
        assert!(s.agent(id, None).is_none());
    }
    fs::remove_file(cask).unwrap();
    assert!(s.agent(id, None).is_none());
}

#[test]
fn uses_only_this_setup_and_effective_non_plugin_mcp_servers() {
    let mut f = Fixture::new();
    executable(f.home(".local/bin/codex", ""));
    f.home(
        ".codex/config.toml",
        &format!(
            r#"
[mcp_servers."a.b"]
command="demo"
[mcp_servers.off]
command="off"
enabled=false
[mcp_servers.personal]
command="global"
[plugins."example@local"]
enabled=true
[projects."{}"]
trust_level="trusted"
[projects."{}"]
trust_level="untrusted"
"#,
            f.path("work").display(),
            f.path("other").display()
        ),
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/.codex-plugin/plugin.json",
        r#"{"name":"example"}"#,
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/mcp.json",
        r#"{"mcpServers":{"plugin":{"command":"program"}}}"#,
    );
    f.home(
        "work/.codex/config.toml",
        "[mcp_servers.personal]\nenabled=false\n[mcp_servers.'test server']\ncommand='project'\n",
    );
    f.home(
        "other/.codex/config.toml",
        "[mcp_servers.dont]\ncommand='other'\n",
    );
    f.home(
        "alternate/config.toml",
        "[mcp_servers.alternate]\ncommand='tool'\n",
    );
    f.roots.added.push(f.path("alternate"));
    let s = scan(&f.roots);
    let id = &setup(&s, ToolId::Codex).id;
    let global = s.agent(id, None).unwrap();
    assert_eq!(global.servers, ["a.b", "personal"]);
    assert!(global.default_home);
    let trusted = s.agent(id, Some(&project_id(&f.path("work")))).unwrap();
    assert_eq!(trusted.servers, ["a.b", "test server"]);
    let untrusted = s.agent(id, Some(&project_id(&f.path("other")))).unwrap();
    assert_eq!(untrusted.servers, global.servers);
    assert!(s.agent(id, Some("unknown")).is_none());
    let alternate = s
        .agent(s.setup_of_folder(&f.path("alternate")).unwrap(), None)
        .unwrap();
    assert_eq!(alternate.servers, ["alternate"]);
    assert!(!alternate.default_home);
    assert_eq!(alternate.home, f.path("alternate"));
}

#[test]
fn quoted_mcp_keys_do_not_become_dotted_paths_and_changes_keep_the_workspace_sandbox() {
    let f = Fixture::new();
    let mut agent = installed(&f, ToolId::Codex);
    agent.servers = vec!["a.b".into(), "test server".into(), "\"\\\n".into()];
    let also = [f.path("also")];
    let review = launch(&agent, TaskKind::Review, &also);
    assert!(review.environment.is_empty());
    assert_eq!(review.remove_environment, ["CODEX_HOME"]);
    assert_eq!(arg(&review, "--output-schema"), &Argument::SchemaFile);
    assert_eq!(arg(&review, "--sandbox"), &"read-only".into());
    assert!(!review.arguments.contains(&"--add-dir".into()));
    agent.default_home = false;
    let change = launch(&agent, TaskKind::Change, &also);
    assert_eq!(change.environment, vec![("CODEX_HOME", agent.home.into())]);
    assert_eq!(
        arg(&change, "--add-dir"),
        &Argument::Text(also[0].clone().into())
    );
    assert!(
        change
            .arguments
            .contains(&r#"default_permissions="layerglass""#.into())
    );
    assert!(change.arguments.contains(&r#"permissions.layerglass={extends=":workspace",filesystem={":workspace_roots"={".codex"="write",".agents"="write"}}}"#.into()));
    for task in [review, change] {
        assert!(task.prompt_on_stdin);
        assert_eq!(task.arguments.last(), Some(&"-".into()));
        for text in [
            "exec",
            "--json",
            "--skip-git-repo-check",
            "--ephemeral",
            "features.hooks=false",
            "features.plugins=false",
            "features.apps=false",
            "notify=[]",
            r#"web_search="disabled""#,
            "features.multi_agent=false",
            "features.multi_agent_v2=false",
            "memories.use_memories=false",
            r#"mcp_servers={"a.b"={enabled=false},"test server"={enabled=false},"\"\\\n"={enabled=false}}"#,
        ] {
            assert!(task.arguments.contains(&text.into()), "{text}");
        }
        for wrong in [
            "--ignore-user-config",
            "danger-full-access",
            "--trust",
            "--web-search",
            "--no-subagents",
            "--no-read-memories",
        ] {
            assert!(!task.arguments.contains(&wrong.into()));
        }
    }
}

#[test]
fn tracks_started_and_completed_patches_and_only_returns_the_final_message() {
    let f = Fixture::new();
    let agent = installed(&f, ToolId::Codex);
    let mut r = agent.command.reader(TaskKind::Change);
    r.line(r#"{"type":"item.completed","item":{"type":"error","severity":"warning","message":"unknown model metadata"}}"#);
    r.line(r#"{"type":"turn.started"}"#);
    let step=r.line(r#"{"type":"item.started","item":{"type":"command_execution","command":"cat sample.txt","status":"in_progress"}}"#).unwrap();
    assert_eq!(
        (step.kind, step.title),
        (StepKind::Command, "cat sample.txt".to_owned())
    );
    let patch = r#"{"type":"item.started","item":{"type":"file_change","id":"patch","changes":[{"path":"A","kind":"add"},{"path":"B","kind":"update"}],"status":"in_progress"}}"#;
    let step = r.line(patch).unwrap();
    assert_eq!(step.edited, [Path::new("A"), Path::new("B")]);
    assert!(
        r.line(
            &patch
                .replace("started", "completed")
                .replace("in_progress", "completed")
        )
        .is_none()
    );
    let extra=r.line(r#"{"type":"item.completed","item":{"type":"file_change","id":"another","changes":[{"path":"C","kind":"delete"}],"status":"completed"}}"#).unwrap();
    assert_eq!(extra.edited, [Path::new("C")]);
    r.line(r#"{"type":"item.completed","item":{"type":"agent_message","phase":"commentary","text":"working"}}"#);
    r.line(r#"{"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":"all done"}}"#);
    r.line(r#"{"type":"turn.completed"}"#);
    assert_eq!(r.finish(Some(0), "").unwrap().text, "all done");
}

#[test]
fn failures_and_incomplete_turns_are_not_answers() {
    let f = Fixture::new();
    let agent = installed(&f, ToolId::Codex);
    for (line, exit, errors, reason) in [
        (
            r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit. Try again tomorrow."}}"#,
            0,
            "",
            FailureReason::LimitReached,
        ),
        (
            r#"{"type":"error","message":"401 Unauthorized"}"#,
            0,
            "",
            FailureReason::SignedOut,
        ),
        (
            r#"{"type":"turn.failed","error":{"message":"Service unavailable"}}"#,
            0,
            "",
            FailureReason::Other,
        ),
        ("", 1, "Use codex login", FailureReason::SignedOut),
        ("", 2, "warning\nconnection failed", FailureReason::Other),
        (
            r#"{"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":"partial"}}"#,
            0,
            "",
            FailureReason::Unreadable,
        ),
        (
            r#"{"type":"turn.completed"}"#,
            0,
            "",
            FailureReason::Unreadable,
        ),
    ] {
        let mut r = agent.command.reader(TaskKind::Review);
        r.line(r#"{"type":"item.completed","item":{"type":"agent_message","phase":"commentary","text":"working"}}"#);
        r.line(line);
        let failure = r.finish(Some(exit), errors).unwrap_err();
        assert_eq!(failure.reason, reason);
        if exit == 2 {
            assert_eq!(failure.detail, "connection failed");
        }
    }
}

#[test]
fn command_progress_shows_the_first_script_line_without_guessing_unknown_wrappers() {
    let f = Fixture::new();
    let agent = installed(&f, ToolId::Codex);
    let mut r = agent.command.reader(TaskKind::Review);
    for (command, expected) in [
        (
            r#"/bin/zsh -lc "sed -n '1,80p' docs/x.md""#,
            "sed -n '1,80p' docs/x.md",
        ),
        ("/bin/bash -c 'cat demo\npwd'", "cat demo"),
        (r#"sh -lc 'echo '"'"'ready'"'"''"#, "echo 'ready'"),
        (r#"zsh -c "echo \"ok\"""#, "echo \"ok\""),
        ("rg x\r\npwd", "rg x"),
        ("git -c 'color.ui=true'", "git -c 'color.ui=true'"),
        ("bash -lc 'echo one' && pwd", "bash -lc 'echo one' && pwd"),
        ("zsh -lc 'unclosed", "zsh -lc 'unclosed"),
    ] {
        let event = serde_json::json!({"type":"item.started","item":{"type":"command_execution","command":command}});
        let p = r.line(&event.to_string()).unwrap();
        assert_eq!(p.kind, StepKind::Command);
        assert_eq!(p.title, expected);
    }
}

#[test]
fn reconnecting_only_counts_as_recovered_after_a_complete_successful_turn() {
    let f = Fixture::new();
    let a = installed(&f, ToolId::Codex);
    for (answer, complete, exit) in [
        (true, true, 0),
        (false, true, 0),
        (true, false, 0),
        (true, true, 1),
    ] {
        let mut r = a.command.reader(TaskKind::Review);
        r.line(r#"{"type":"turn.started"}"#);
        r.line(r#"{"type":"error","message":"Reconnecting... 1/5"}"#);
        if answer {
            r.line(r#"{"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":"example"}}"#);
        }
        if complete {
            r.line(r#"{"type":"turn.completed"}"#);
        }
        let result = r.finish(Some(exit), "");
        if answer && complete && exit == 0 {
            assert_eq!(result.unwrap().text, "example");
        } else {
            assert_eq!(result.unwrap_err().detail, "Reconnecting... 1/5");
        }
    }
    let mut r = a.command.reader(TaskKind::Review);
    r.line(r#"{"type":"turn.failed","error":{"message":"quota exceeded"}}"#);
    r.line(r#"{"type":"item.completed","item":{"type":"agent_message","phase":"final_answer","text":"partial"}}"#);
    r.line(r#"{"type":"turn.completed"}"#);
    assert_eq!(
        r.finish(Some(0), "").unwrap_err().reason,
        FailureReason::LimitReached
    );
}
