#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::programs::client;
use super::*;
use layerglass_core::{Roots, scan};

#[test]
fn zcode_gets_a_private_runtime_home_and_keeps_the_selected_model_directory() {
    let (_dir, agent) = client(
        "zcode",
        4,
        ".zcode/cli/config.json",
        r#"
test "$HOME" != "$PWD"
grep -q '"mcp":false' "$HOME/.zcode/cli/config.json"
test "$ZCODE_PERSONAL_PROVIDER_CONFIG_FILE" = "$PWD/v2/provider_config.json"
test "$ZCODE_DATA_BASE_DIR/.zcode" = "$PWD"
test "$1" = '--prompt' && test "$2" = 'hello world'
printf '{"type":"result","response":"%s"}\n' "$HOME"
"#,
    );
    let result = execute(&agent).unwrap();
    assert!(result.text.contains("layerglass-"));
    assert!(!Path::new(&result.text).exists());
    assert_eq!(
        fs::read_to_string(agent.home.join("cli/config.json")).unwrap(),
        "{}"
    );
}

#[test]
fn attachments_reject_parent_and_absolute_paths() {
    let mut files = crate::run::command::Attachments::default();
    for name in ["../test", "/test", "dir/../../test", ""] {
        assert_eq!(
            files.write(name, "x").unwrap_err().to_string(),
            "invalid attachment name"
        );
    }
}

#[test]
fn openclaw_desktop_uses_its_own_bun_script_and_sqlite_together() {
    let (temp, cli) = client("openclaw", 6, ".openclaw/openclaw.json", "exit 1");
    let base = temp.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        system: base.join("system"),
        user_name: None,
        added: vec![],
    };
    let contents = roots.system.join("Applications/OpenClaw.app/Contents");
    executable(&contents.join("MacOS/OpenClaw"), "exit 1");
    fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0"?><plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>OpenClaw</string>
        </dict></plist>"#,
    )
    .unwrap();
    let runtime = contents.join("Resources/runtime");
    let bun = runtime.join("bin/bun");
    executable(
        &bun,
        r#"
runtime="${0%/bin/bun}"
test "$1" = "$runtime/lib/node_modules/openclaw/openclaw.mjs"
test "$OPENCLAW_SQLITE_LIBRARY" = "$runtime/lib/libsqlite3.dylib"
test "$OPENCLAW_NO_RESPAWN" = 1
test "$2 $3 $4" = "agent exec --json"
test "$(cat)" = "hello world"
printf '%s\n' '{"ok":true,"status":"ok","final":"bundled"}'
"#,
    );
    let script = runtime.join("lib/node_modules/openclaw/openclaw.mjs");
    let library = runtime.join("lib/libsqlite3.dylib");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    let _scope = crate::fixture::scope();
    let snapshot = scan(&roots);
    let id = &snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == cli.tool)
        .unwrap()
        .setups[0]
        .id;
    let selected = || snapshot.agent(id, None).unwrap();
    fs::write(&script, "").unwrap();
    assert_eq!(selected().program, cli.program);
    fs::write(&library, "").unwrap();
    let desktop = selected();
    assert_eq!(desktop.program, bun);
    assert_eq!(execute(&desktop).unwrap().text, "bundled");
    fs::remove_file(script).unwrap();
    assert_eq!(selected().program, cli.program);
}

#[test]
fn openclaw_reads_the_prompt_from_stdin_and_reports_an_exec_failure() {
    for ok in [true, false] {
        let result = if ok {
            r#"{
  "ok": true,
  "status": "ok",
  "final": "answer",
  "toolSummary": {
    "tools": ["read"]
  }
}"#
        } else {
            r#"{
  "ok": false,
  "status": "error",
  "error": {
    "kind": "rate_limit",
    "message": "try later"
  }
}"#
        };
        let (_dir, agent) = client(
            "openclaw",
            6,
            ".openclaw/openclaw.json",
            &format!(
                r#"
test "$1 $2 $3 $4 $5" = 'agent exec --json --message-file -'
test "$(cat)" = 'hello world'
printf '%s\n' '{result}'
"#
            ),
        );
        let answer = execute(&agent);
        if ok {
            assert_eq!(answer.unwrap().text, "answer");
        } else {
            let failure = answer.unwrap_err();
            assert_eq!(failure.reason, FailureReason::LimitReached);
            assert_eq!(failure.detail, "try later");
        }
    }
}

#[test]
fn antigravity_receives_one_json_event_and_a_private_schema_file() {
    let (_dir, agent) = client(
        "agy",
        7,
        ".gemini/antigravity-cli/settings.json",
        r#"
test "$1" = '--no-server'
test "$8" = '--json-schema'
test "$(cat "$9")" = '{}'
test "$(cat)" = '{"event":"user","message":{"content":"hello\nworld"}}'
printf '{"event":"result","result":{"status":"SUCCESS","structured_output":{"word":"violet"}}}\n'
"#,
    );
    let mut j = job(&agent);
    j.task.kind = TaskKind::Review;
    j.prompt = "hello\nworld";
    assert_eq!(
        run(&j, &Cancel::default(), &mut |_| {}).unwrap().text,
        r#"{"word":"violet"}"#
    );
}

#[test]
fn failures_drop_echoed_task_lines_but_keep_the_reason_and_other_details() {
    let prompt = "[Layerglass task]\nsynthetic-customer-note-906\n一二三四五六七八九十一二三四五六七八九十\nshort notice";
    for (script, expected) in [
        (
            r#"awk '/^\[Layerglass task\]/ || /synthetic-customer/ {printf "%s ",$0} END {print ""}' >&2
exit 1"#,
            "",
        ),
        (
            r#"cat > /dev/null
printf '%s\n' '{"ok":false,"status":"error","error":{"message":"[Layerglass task]\nsynthetic-customer-note-906\n一二三四五六七八九十一二三四五六七八九十\nshort notice\ntry later"}}'"#,
            "short notice\ntry later",
        ),
    ] {
        let (_dir, agent) = client("openclaw", 6, ".openclaw/openclaw.json", script);
        let task = Job {
            prompt,
            ..job(&agent)
        };
        let failure = run(&task, &Cancel::default(), &mut |_| {}).unwrap_err();
        assert_eq!(failure.reason, FailureReason::Other);
        assert_eq!(failure.detail, expected);
    }
}
