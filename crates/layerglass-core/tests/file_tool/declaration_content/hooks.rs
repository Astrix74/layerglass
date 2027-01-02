use super::*;
use layerglass_core::model::declaration::{HookContent, State};

fn hook(d: &Declaration) -> &HookContent {
    let Some(Content::Hook(h)) = &d.content else {
        panic!("{d:?}")
    };
    assert_eq!(d.owner, Some(FieldOwner::Hook));
    assert!(d.value.is_none());
    h
}

#[test]
fn actions_keep_their_own_event_matcher_and_masked_command() {
    let f = Fixture::new();
    let token = "sk-fake012345678901234567890";
    f.home(".kimi-code/config.toml", &format!("[[hooks]]\nevent='PreToolUse'\nmatcher='Write'\ncommand='run {token}'\n[[hooks]]\nevent='Stop'\ncommand=42\n"));
    let c = read(&f, "Kimi Code", None);
    let i = item(&c, "PreToolUse");
    let h = hook(declaration(i));
    assert_eq!(h.event, "PreToolUse");
    assert_eq!(h.handler, "command");
    assert_eq!(h.matcher.as_deref(), Some("Write"));
    assert!(!h.runs.contains(token) && h.runs.starts_with("run "));
    let view = c.scan.read_file(&i.file).unwrap();
    assert_eq!(
        c.scan.reveal_secret(&i.file, 0, &view.revision).unwrap(),
        token
    );
    assert!(c.scan.reveal_secret(&i.file, 0, "old").is_err());
    let invalid = row(&c, "Stop");
    assert_eq!(hook(invalid).runs, "");
    assert_eq!(fields(invalid), ["command"]);
}

#[test]
fn grouped_process_actions_show_arguments_once() {
    let f = Fixture::new();
    f.home(
        ZC,
        r#"{"hooks":{"enabled":true,"events":{"PreToolUse":[{"matcher":"Bash","hooks":[
        {"type":"process","command":"node","args":["x y.js","--flag"]},
        {"type":"command","command":"echo done"},
        {"type":"process","command":"node","args":[2]},
        42]}]}}}"#,
    );
    let c = read(&f, "ZCode", None);
    let rows: Vec<_> = c
        .items
        .iter()
        .filter(|i| i.name == "PreToolUse")
        .map(declaration)
        .collect();
    assert_eq!(rows.len(), 4);
    let first = hook(rows[0]);
    assert_eq!(first.matcher.as_deref(), Some("Bash"));
    assert_eq!(first.event, "PreToolUse");
    assert_eq!(first.handler, "process");
    assert_eq!(first.runs, r#"["node", "x y.js", "--flag"]"#);
    assert!(rows[0].fields.is_empty());
    assert_eq!(hook(rows[1]).runs, "echo done");
    assert_eq!(hook(rows[2]).runs, "node");
    assert_eq!(fields(rows[2]), ["args"]);
    assert!(matches!(&rows[3].content,Some(Content::Value(v)) if v.text=="42"));
}

#[test]
fn a_named_hook_has_one_row_per_action_and_keeps_invalid_siblings() {
    let f = Fixture::new();
    f.home(
        ".gemini/config/hooks.json",
        r#"{
        "lint":{"PreToolUse":[{"matcher":"read","hooks":[
          {"command":"check","timeout":3},
          {"command":7},
          false]}],
          "Stop":[{"command":"finish"}]},
        "off":{"enabled":false,"Stop":[{"command":"a"},{"command":"b"}]},
        "empty":{"Stop":[{"command":7}]}
    }"#,
    );
    let c = read(&f, "Antigravity CLI", None);
    let rows: Vec<_> = c.items.iter().filter(|i| i.name == "lint").collect();
    assert_eq!(rows.len(), 4);
    let valid = declaration(rows[0]);
    assert_eq!(hook(valid).event, "PreToolUse");
    assert_eq!(hook(valid).matcher.as_deref(), Some("read"));
    assert_eq!(hook(valid).handler, "command");
    assert_eq!(hook(valid).runs, "check");
    assert_eq!(fields(valid), ["timeout"]);
    assert_eq!(rows[0].lines.unwrap().from, 3);
    assert_eq!(declaration(rows[1]).state, State::Invalid);
    assert_eq!(fields(declaration(rows[1])), ["command"]);
    assert!(matches!(
        &declaration(rows[2]).content,
        Some(Content::Value(_))
    ));
    assert_eq!(hook(declaration(rows[3])).event, "Stop");
    assert_eq!(hook(declaration(rows[3])).matcher, None);
    assert_eq!(declaration(rows[3]).state, State::Selected);
    let disabled: Vec<_> = c
        .items
        .iter()
        .filter(|i| i.name == "off")
        .map(declaration)
        .collect();
    assert_eq!(disabled.len(), 2);
    assert!(disabled.iter().all(|d| d.state == State::Disabled));
    assert_eq!(row(&c, "empty").state, State::Invalid);
    assert_eq!(fields(row(&c, "empty")), ["Stop"]);
}

#[test]
fn an_internal_hook_switch_remains_a_setting() {
    let f = Fixture::new();
    f.home(OW, "{hooks:{internal:{entries:{audit:{enabled:false}}}}}");
    let c = read(&f, "OpenClaw", None);
    assert!(matches!(
        &row(&c, "hooks.internal.entries.audit").content,
        Some(Content::Setting(_))
    ));
}

#[test]
fn openclaw_hook_lists_events_handler_and_requirements_without_environment_values() {
    let f = Fixture::new();
    f.home(OW,r#"{hooks:{internal:{enabled:true,entries:{audit:{enabled:true,env:{WORK_KEY:"fixture-private-key"}}}}}}"#);
    f.home(".openclaw/hooks/audit/HOOK.md",r#"---
name: audit
description: test
metadata: {"openclaw":{"events":["command:new","command:reset"],"requires":{"bins":["git"],"anyBins":["node","bun"],"env":["WORK_KEY"]}}}
---
"#);
    f.home(".openclaw/hooks/audit/handler.ts", "test");
    f.home(".openclaw/hooks/audit/index.js", "test");
    let c = read(&f, "OpenClaw", None);
    let entry = row(&c, "audit");
    let action = json!(hook(entry));
    assert_eq!(action["event"], "command:new, command:reset");
    assert_eq!(action["runs"], "handler.ts");
    assert_eq!(action["requirements"]["bins"], json!(["git"]));
    assert_eq!(action["requirements"]["anyBins"], json!(["node", "bun"]));
    assert_eq!(action["requirements"]["env"], json!(["WORK_KEY"]));
    assert!(entry.contents.is_some());
    assert!(!json!(entry).to_string().contains("fixture-private-key"));
}
