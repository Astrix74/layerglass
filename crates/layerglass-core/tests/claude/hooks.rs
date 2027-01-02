//! Checks where hooks are declared, what each handler specifies, and which files its command
//! references.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{
    Detail, FileState, Hook, HookOff, Item, KindId, MarkKind, Report, Source, UseHow, UseState,
};
use layerglass_core::scan;

fn hooks(report: &Report) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Hooks)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default()
}

fn hook(item: &Item) -> &Hook {
    match &item.detail {
        Detail::Hook(h) => h,
        other => panic!("not a hook: {other:?}"),
    }
}

#[test]
fn each_handler_is_a_row_with_its_event_matcher_and_fields() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": {
          "PreToolUse": [
            { "matcher": "Bash", "hooks": [
              { "type": "command", "command": "echo one", "timeout": 10 },
              { "type": "http", "url": "https://hook.example/x", "headers": { "Authorization": "Bearer sk-hook-demo-1234567890abcdef" } }
            ] }
          ],
          "Stop": [
            { "hooks": [
              { "type": "prompt", "prompt": "Is it done?" },
              { "type": "mcp_tool", "server": "memory", "tool": "save" }
            ] }
          ]
        } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = hooks(report);
    let runs: Vec<&str> = items.iter().map(|i| hook(i).runs.as_str()).collect();
    assert_eq!(
        runs,
        [
            "echo one",
            "https://hook.example/x",
            "Is it done?",
            "memory save"
        ]
    );
    let first = hook(items[0]);
    assert_eq!(first.event, "PreToolUse");
    assert_eq!(first.matcher.as_deref(), Some("Bash"));
    assert_eq!(first.handler, "command");
    assert_eq!(first.fields[0].name, "timeout");
    assert_eq!(items[0].source, Source::User);
    assert!(items[0].lines.is_some());
    assert_eq!(hook(items[1]).handler, "http");
    assert_eq!(hook(items[2]).matcher, None);
    let json = serde_json::to_string(report).expect("json");
    assert!(!json.contains("sk-hook-demo"));
}

#[test]
fn exec_hook_display_distinguishes_spaced_and_empty_arguments() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":"echo","args":["one two", "", "line\nbreak"]},
            {"type":"command","command":"echo","args":["one", "two", "", "line\nbreak"]}
        ]}]}}"#,
    );
    let scan = scan(&f.roots);
    let items = hooks(scan.report());
    assert_eq!(
        hook(items[0]).runs,
        r#"["echo", "one two", "", "line\nbreak"]"#
    );
    assert_eq!(
        hook(items[1]).runs,
        r#"["echo", "one", "two", "", "line\nbreak"]"#
    );
    assert_ne!(items[0].id, items[1].id);
}

#[test]
fn a_commands_paths_are_followed_to_the_files_they_name() {
    let f = Fixture::new();
    f.home(".claude/hooks/guard.sh", "#!/bin/sh\nexit 0\n");
    f.bytes("bin/tool", &[0, 1, 2, 3]);
    let home = f.roots.home.display().to_string();
    f.home(
        ".claude/settings.json",
        &format!(
            r#"{{ "hooks": {{ "Stop": [ {{ "hooks": [
              {{ "type": "command", "command": "{home}/bin/tool \"$HOME/.claude/hooks/guard.sh\" ~/gone.sh \"$HOME/My Tools/absent.sh\" > \"$HOME/My Tools/output.txt\" 2>/dev/null; jq -r '.a/b' | xargs rustfmt ./relative.sh $OTHER/x.sh" }},
              {{ "type": "command", "command": "\"${{HOME-}}/.claude/hooks/guard.sh\"" }},
              {{ "type": "command", "command": "{home}/.claude/hooks/guard.sh", "args": ["--config", "$HOME/literal.json", "{home}/My Tools/gone too.json", "~/literal-too.json"] }}
            ] }} ] }} }}"#
        ),
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = hooks(report);
    let uses = &hook(items[0]).uses;
    let found: Vec<(&str, UseState)> = uses.iter().map(|u| (u.text.as_str(), u.state)).collect();
    // Exclude program names and redirection targets from files to read. Leave relative paths and
    // variables unresolved when the context is insufficient.
    assert_eq!(
        found,
        [
            ("~/.claude/hooks/guard.sh", UseState::Found),
            ("~/gone.sh", UseState::Missing),
            ("~/My Tools/absent.sh", UseState::Missing),
        ]
    );
    assert!(uses.iter().all(|u| u.how == UseHow::Argument));
    let file = uses[0].file.as_deref().expect("a file");
    assert!(scan.read_file(file).expect("view").text.contains("exit 0"));
    assert!(!report.files.iter().any(|m| m.name == "tool"));
    assert_eq!(hook(items[1]).uses[0].state, UseState::Found);
    // When `args` is present, pass the arguments directly and preserve $ and ~ literally.
    let exec = &hook(items[2]).uses;
    assert_eq!(exec.len(), 2);
    assert_eq!(exec[0].state, UseState::Found);
    assert_eq!(exec[1].text, "~/My Tools/gone too.json");
    assert_eq!(exec[1].state, UseState::Missing);
}

#[test]
fn a_credential_file_a_command_names_is_listed_but_never_opened() {
    let f = Fixture::new();
    // The file starts with a NUL byte. Reading its body by mistake would exclude it as binary,
    // letting the test distinguish the two read strategies.
    f.bytes(".ssh/id_rsa", &[0, 0, 0, 1, 2, 3]);
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "ssh -i ~/.ssh/id_rsa deploy@example.com true" }
        ] } ] } }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let uses = &hook(hooks(report)[0]).uses;
    let found: Vec<(&str, UseState)> = uses.iter().map(|u| (u.text.as_str(), u.state)).collect();
    assert_eq!(found, [("~/.ssh/id_rsa", UseState::Found)]);
    let id = uses[0].file.as_deref().expect("a file");
    let meta = report.files.iter().find(|m| m.id == id).expect("listed");
    assert_eq!(meta.state, FileState::Sensitive);
}

#[test]
fn a_file_behind_a_symlink_loop_is_missing_not_on_the_network() {
    let f = Fixture::new();
    let a = f.path("bin/loop-a.sh");
    let b = f.path("bin/loop-b.sh");
    f.link(&b, "bin/loop-a.sh");
    f.link(&a, "bin/loop-b.sh");
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "~/bin/loop-a.sh" }
        ] } ] } }"#,
    );
    let scan = scan(&f.roots);
    let uses = &hook(hooks(scan.report())[0]).uses;
    let found: Vec<(&str, UseState)> = uses.iter().map(|u| (u.text.as_str(), u.state)).collect();
    assert_eq!(found, [("~/bin/loop-a.sh", UseState::Missing)]);
}

#[test]
fn a_marketplace_entry_loads_hooks_only_when_they_are_written_as_one_object() {
    let f = Fixture::new();
    let cache = f.path(".claude/plugins/cache/official");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{
              "listed@official": [{{ "scope": "user", "installPath": "{0}/listed/1.0.0" }}],
              "inline@official": [{{ "scope": "user", "installPath": "{0}/inline/1.0.0" }}]
            }} }}"#,
            cache.display()
        ),
    );
    let market = f.path(".claude/plugins/marketplaces/official");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "official": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    let stop = |text: &str| {
        format!(
            r#"{{ "Stop": [ {{ "hooks": [ {{ "type": "command", "command": "{text}" }} ] }} ] }}"#
        )
    };
    // Marketplace entries accept only inline objects for `hooks` here. Paths and arrays follow the
    // tool's current rules.
    f.home(
        ".claude/plugins/marketplaces/official/.claude-plugin/marketplace.json",
        &format!(
            r#"{{ "plugins": [
              {{ "name": "listed", "hooks": [ {} ] }},
              {{ "name": "inline", "hooks": {} }}
            ] }}"#,
            stop("echo listed"),
            stop("echo inline")
        ),
    );
    for name in ["listed", "inline"] {
        f.home(
            &format!(".claude/plugins/cache/official/{name}/1.0.0/.claude-plugin/plugin.json"),
            &format!(r#"{{ "name": "{name}" }}"#),
        );
    }
    f.enable_plugin("listed@official");
    f.enable_plugin("inline@official");
    let scan = scan(&f.roots);
    let runs: Vec<String> = hooks(scan.report())
        .iter()
        .map(|i| hook(i).runs.clone())
        .collect();
    assert_eq!(runs, ["echo inline"]);
}

#[test]
fn a_plugin_listing_its_default_file_again_reads_it_once_and_an_entry_replaces_only_the_manifests()
{
    let f = Fixture::new();
    let root = ".claude/plugins/cache/official/p/1.0.0";
    let install = f.path(root);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@official": [{{ "scope": "user", "installPath": "{}" }}] }} }}"#,
            install.display()
        ),
    );
    let market = f.path(".claude/plugins/marketplaces/official");
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(
            r#"{{ "official": {{ "installLocation": "{}" }} }}"#,
            market.display()
        ),
    );
    f.home(
        ".claude/plugins/marketplaces/official/.claude-plugin/marketplace.json",
        r#"{ "plugins": [{ "name": "p", "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "echo entry" } ] } ] } }] }"#,
    );
    let handler =
        |text: &str| format!(r#"{{ "hooks": [ {{ "type": "command", "command": "{text}" }} ] }}"#);
    f.home(
        &format!("{root}/hooks/hooks.json"),
        &format!(
            r#"{{ "hooks": {{ "Stop": [ {} ] }} }}"#,
            handler("echo file")
        ),
    );
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        &format!(
            r#"{{ "name": "p", "hooks": [ "./hooks/hooks.json", {{ "Stop": [ {} ], "SessionEnd": [ {} ] }} ] }}"#,
            handler("echo manifest"),
            handler("echo kept")
        ),
    );
    f.enable_plugin("p@official");
    let scan = scan(&f.roots);
    let items = hooks(scan.report());
    let runs: Vec<&str> = items.iter().map(|i| hook(i).runs.as_str()).collect();
    assert_eq!(runs, ["echo file", "echo kept", "echo entry"]);
    let mut ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

#[test]
fn a_plugins_hooks_load_from_its_file_and_its_manifest_with_its_folder_filled_in() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    let install = f.path(root);
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "plugins": {{ "p@m": [{{ "scope": "user", "installPath": "{}", "version": "1.0.0" }}] }} }}"#,
            install.display()
        ),
    );
    f.home(
        &format!("{root}/hooks/hooks.json"),
        r#"{ "description": "A gate", "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "node \"${CLAUDE_PLUGIN_ROOT}/scripts/gate.mjs\"" }
        ] } ] } }"#,
    );
    f.home(&format!("{root}/scripts/gate.mjs"), "console.log(1)\n");
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{ "name": "p", "hooks": [ "./more/hooks.json", { "SessionEnd": [ { "hooks": [ { "type": "command", "command": "echo inline" } ] } ] } ] }"#,
    );
    f.home(
        &format!("{root}/more/hooks.json"),
        r#"{ "hooks": { "SessionStart": [ { "hooks": [ { "type": "command", "command": "echo more" } ] } ] } }"#,
    );
    f.enable_plugin("p@m");
    let scan = scan(&f.roots);
    let report = scan.report();
    let items = hooks(report);
    let events: Vec<&str> = items.iter().map(|i| hook(i).event.as_str()).collect();
    assert_eq!(events, ["Stop", "SessionStart", "SessionEnd"]);
    assert_eq!(items[0].source, Source::Plugin);
    assert!(items[0].plugin.is_some());
    assert_eq!(hook(items[0]).description.as_deref(), Some("A gate"));
    let uses = &hook(items[0]).uses;
    assert_eq!(uses[0].state, UseState::Found);
    assert!(uses[0].text.ends_with("scripts/gate.mjs"));
}

#[test]
fn a_hook_keeps_its_id_when_moved_and_a_copy_gets_its_own() {
    let f = Fixture::new();
    let write = |text: &str| {
        f.home(".claude/settings.json", text);
    };
    write(
        r#"{ "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "echo a" },
          { "type": "command", "command": "echo b" },
          { "type": "command", "command": "echo b" }
        ] } ] } }"#,
    );
    let first = scan(&f.roots);
    let ids =
        |report: &Report| -> Vec<String> { hooks(report).iter().map(|i| i.id.clone()).collect() };
    let before = ids(first.report());
    assert_eq!(before.len(), 3);
    assert_ne!(before[1], before[2]);
    write(
        r#"{ "theme": "dark", "hooks": { "Stop": [ { "hooks": [
          { "type": "command", "command": "echo b" },
          { "type": "command", "command": "echo a" }
        ] } ] } }"#,
    );
    let second = scan(&f.roots);
    let after = ids(second.report());
    assert_eq!(after[0], before[1]);
    assert_eq!(after[1], before[0]);
}

#[test]
fn the_whole_file_labels_each_handler_and_a_broken_file_says_what_it_hides() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        "{\n  \"hooks\": {\n    \"Stop\": [\n      {\n        \"hooks\": [\n          {\n            \"type\": \"command\",\n            \"command\": \"echo a\"\n          }\n        ]\n      }\n    ]\n  }\n}\n",
    );
    let good = scan(&f.roots);
    let report = good.report();
    let item = hooks(report)[0];
    let view = good.read_file(&item.file).expect("view");
    let mark = view
        .marks
        .iter()
        .find(|m| m.kind == MarkKind::Defines)
        .expect("a label");
    assert_eq!(mark.defines, Some(KindId::Hooks));
    assert_eq!(mark.item.as_deref(), Some(item.id.as_str()));
    assert_eq!(mark.line, 8);

    f.home(".claude/settings.json", "{ \"hooks\": \n");
    let broken = scan(&f.roots);
    let report = broken.report();
    let kind = report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Hooks)
        .expect("hooks");
    assert!(kind.items.is_empty());
    assert_eq!(kind.unread.len(), 1);
}

#[test]
fn hooks_that_are_turned_off_say_so() {
    let f = Fixture::new();
    let hooks_json = r#""hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "echo mine" } ] } ] }"#;
    f.home(
        ".claude/settings.json",
        &format!("{{ \"disableAllHooks\": true, {hooks_json} }}"),
    );
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "echo company" } ] } ] } }"#,
    );
    let first = scan(&f.roots);
    let off = |report: &Report| -> Vec<(String, Option<HookOff>)> {
        hooks(report)
            .iter()
            .map(|i| (hook(i).runs.clone(), hook(i).off))
            .collect()
    };
    // Personal configuration switches don't disable managed hooks.
    assert_eq!(
        off(first.report()),
        [
            ("echo company".to_owned(), None),
            ("echo mine".to_owned(), Some(HookOff::DisableAllHooks)),
        ]
    );
    f.home(".claude/settings.json", &format!("{{ {hooks_json} }}"));
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{ "allowManagedHooksOnly": true, "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "echo company" } ] } ] } }"#,
    );
    let second = scan(&f.roots);
    assert_eq!(
        off(second.report()),
        [
            ("echo company".to_owned(), None),
            ("echo mine".to_owned(), Some(HookOff::AllowManagedHooksOnly)),
        ]
    );
}

#[test]
fn a_program_of_any_size_isnt_what_a_command_runs_and_a_helpers_file_waits_to_be_asked_for() {
    let f = Fixture::new();
    // Create a file larger than the normal limit for reading an entire file.
    let mut program = vec![0_u8; 5 * 1024 * 1024];
    program[0] = 0x7f;
    f.bytes("bin/big", &program);
    f.home("x.py", "print(1)\n");
    f.home("keys/anthropic.txt", "abc\n");
    let home = f.roots.home.display().to_string();
    f.home(
        ".claude/settings.json",
        &format!(
            r#"{{ "apiKeyHelper": "cat ~/keys/anthropic.txt", "hooks": {{ "Stop": [ {{ "hooks": [ {{ "type": "command", "command": "{home}/bin/big run ~/x.py" }} ] }} ] }} }}"#
        ),
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let uses = &hook(hooks(report)[0]).uses;
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].text, "~/x.py");
    let settings = &report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .expect("settings")
        .items;
    let Detail::Setting(helper) = &settings
        .iter()
        .find(|i| i.name == "apiKeyHelper")
        .expect("helper")
        .detail
    else {
        panic!("not a setting");
    };
    assert_eq!(helper.uses[0].how, UseHow::Credential);
}

#[test]
fn a_settings_key_leads_to_the_hooks_it_holds_and_the_file_its_command_runs() {
    let f = Fixture::new();
    f.home(".claude/statusline.sh", "#!/bin/sh\n");
    f.home(
        ".claude/settings.json",
        r#"{
          "statusLine": { "type": "command", "command": "bash ~/.claude/statusline.sh" },
          "hooks": { "Stop": [ { "matcher": "x", "hooks": [ { "type": "command", "command": "echo a" } ] } ] }
        }"#,
    );
    let scan = scan(&f.roots);
    let report = scan.report();
    let settings = &report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .expect("settings")
        .items;
    let uses_of = |name: &str| match &settings.iter().find(|i| i.name == name).expect(name).detail {
        Detail::Setting(s) => s.uses.clone(),
        other => panic!("not a setting: {other:?}"),
    };
    let status = uses_of("statusLine");
    assert_eq!(status[0].how, UseHow::Argument);
    assert_eq!(status[0].state, UseState::Found);
    let held = uses_of("hooks");
    assert_eq!(held[0].how, UseHow::Has);
    assert_eq!(held[0].text, "Stop · x");
    assert_eq!(held[0].item.as_deref(), Some(hooks(report)[0].id.as_str()));
}

#[test]
fn missing_or_unknown_hook_types_keep_fields_without_resolving_commands() {
    let f = Fixture::new();
    f.home("hidden.sh", "echo test");
    f.home(".claude/settings.json", &serde_json::json!({"hooks":{"Stop":[{"hooks":[
        {"command":f.path("hidden.sh")},
        {"type":"future","command":f.path("hidden.sh"),"url":"https://example.test","args":["a"],"prompt":"keep"}
    ]}]}}).to_string());
    let s = scan(&f.roots);
    let items = hooks(s.report());
    assert_eq!(items.len(), 2);
    assert_eq!(hook(items[0]).handler, "");
    assert_eq!(hook(items[1]).handler, "future");
    assert_eq!(hook(items[1]).fields.len(), 5);
    for item in items {
        assert_eq!(hook(item).off, Some(HookOff::InvalidType));
        assert!(hook(item).uses.is_empty());
        assert!(hook(item).runs.is_empty());
    }
    assert!(!s.report().files.iter().any(|file| file.name == "hidden.sh"));
}

#[test]
fn exec_form_keeps_executable_and_argument_references_distinct() {
    let f = Fixture::new();
    let executable = f.home("run.sh", "#!/bin/sh\necho test");
    let input = f.home("input.json", "{}");
    f.home(
        ".claude/settings.json",
        &serde_json::json!({"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":executable,"args":[input]}
        ]}]}})
        .to_string(),
    );
    let s = scan(&f.roots);
    let uses = &hook(hooks(s.report())[0]).uses;
    assert_eq!(
        uses.iter().map(|used| used.how).collect::<Vec<_>>(),
        [UseHow::Run, UseHow::Argument]
    );
}

#[test]
fn one_file_keeps_argument_and_executable_uses_in_the_same_command() {
    let f = Fixture::new();
    let script = f.home("run.sh", "#!/bin/sh\necho test");
    f.home(
        ".claude/settings.json",
        &serde_json::json!({"hooks":{"Stop":[{"hooks":[
            {"type":"command","command":format!("cat {} && {}", script.display(), script.display())}
        ]}]}})
        .to_string(),
    );
    let s = scan(&f.roots);
    let uses = &hook(hooks(s.report())[0]).uses;
    assert_eq!(
        uses.iter().map(|used| used.how).collect::<Vec<_>>(),
        [UseHow::Argument, UseHow::Run]
    );
    assert_eq!(uses[0].file, uses[1].file);
}

#[test]
fn http_hooks_use_the_effective_url_list_and_keep_session_values_unknown() {
    let f = Fixture::new();
    let settings = ".claude/settings.json";
    f.home(
        settings,
        r#"{"allowedHttpHookUrls":["https://allowed.example.invalid/check/*","http://localhost:*"],"hooks":{"Stop":[{"hooks":[
            {"type":"http","url":"https://ALLOWED.example.invalid./check/one"},
            {"type":"http","url":"http://localhost:12345/a/path"},
            {"type":"http","url":"https://other.example.invalid/check/one"},
            {"type":"http","url":"https://example.invalid/${SESSION_ID}"}
        ]}]}}"#,
    );
    let result = scan(&f.roots);
    let entries = hooks(result.report());
    assert_eq!(
        entries
            .iter()
            .map(|entry| hook(entry).off)
            .collect::<Vec<_>>(),
        [
            None,
            None,
            Some(HookOff::HttpUrlBlocked),
            Some(HookOff::UnknownHttpUrl)
        ]
    );
    f.home(
        settings,
        r#"{"allowedHttpHookUrls":[],"hooks":{"Stop":[{"hooks":[{"type":"http","url":"https://example.invalid/"}]}]}}"#,
    );
    let result = scan(&f.roots);
    assert_eq!(
        hook(hooks(result.report())[0]).off,
        Some(HookOff::HttpUrlBlocked)
    );
}

fn frontmatter(name: &str, event: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Fixture\nhooks:\n  {event}:\n    - hooks:\n        - type: command\n          command: echo fixture\n---\n"
    )
}

#[test]
fn personal_and_plugin_frontmatter_hooks_keep_their_component_and_line() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/personal/SKILL.md",
        &frontmatter("personal", "PreToolUse"),
    );
    f.home(".claude/agents/helper.md", &frontmatter("helper", "Stop"));
    let root = ".claude/plugins/cache/source/fixture/1.0.0";
    f.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"fixture@source":true}}"#,
    );
    f.home(".claude/plugins/installed_plugins.json", &format!(r#"{{"version":2,"plugins":{{"fixture@source":[{{"scope":"user","installPath":"{}","version":"1.0.0"}}]}}}}"#, f.path(root).display()));
    f.home(
        &format!("{root}/skills/included/SKILL.md"),
        &frontmatter("included", "PreToolUse"),
    );
    f.home(
        &format!("{root}/agents/included.md"),
        &frontmatter("included-agent", "Stop"),
    );

    let scanned = scan(&f.roots);
    let entries = hooks(scanned.report());
    for (name, kind, source, fire, off) in [
        ("personal", KindId::Skills, Source::User, "PreToolUse", None),
        (
            "helper",
            KindId::Subagents,
            Source::User,
            "SubagentStop",
            None,
        ),
        (
            "included",
            KindId::Skills,
            Source::Plugin,
            "PreToolUse",
            None,
        ),
        (
            "included-agent",
            KindId::Subagents,
            Source::Plugin,
            "Stop",
            Some(HookOff::PluginAgentHooks),
        ),
    ] {
        let row = entries
            .iter()
            .find(|entry| {
                hook(entry)
                    .context
                    .as_ref()
                    .is_some_and(|context| context.name.ends_with(name))
            })
            .expect(name);
        let handler = hook(row);
        let context = handler.context.as_ref().unwrap();
        assert_eq!(
            (
                context.kind,
                row.source,
                handler.event.as_str(),
                handler.off
            ),
            (kind, source, fire, off)
        );
        if source == Source::Plugin {
            assert!(row.plugin.is_some());
        }
        let original = scanned.read_file(&row.file).expect("frontmatter");
        assert!(
            original
                .marks
                .iter()
                .any(|mark| mark.item.as_deref() == Some(&row.id) && mark.line == 8)
        );
    }

    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"strictPluginOnlyCustomization":["hooks"]}"#,
    );
    let restricted = scan(&f.roots);
    let personal = hooks(restricted.report())
        .into_iter()
        .find(|row| {
            hook(row)
                .context
                .as_ref()
                .is_some_and(|ctx| ctx.name == "personal")
        })
        .unwrap();
    assert_eq!(hook(personal).off, Some(HookOff::PluginOnly));
}

#[test]
fn project_frontmatter_uses_the_saved_trust_and_restates_an_inactive_personal_skill() {
    let f = Fixture::new();
    f.home(
        ".claude/skills/direct/SKILL.md",
        &frontmatter("direct", "PreToolUse"),
    );
    f.home(
        "work/app/.claude/skills/project-skill/SKILL.md",
        &frontmatter("project-skill", "PreToolUse"),
    );
    f.home(
        "work/app/.claude/agents/project-agent.md",
        &frontmatter("project-agent", "Stop"),
    );
    let set_trust = |trusted| {
        f.home(".claude.json", &format!(r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":{trusted},"lastSessionId":"fixture"}}}}}}"#, f.path("work/app").display()))
    };
    f.home(
        "work/app/.claude/settings.json",
        r#"{"skillOverrides":{"direct":"off"}}"#,
    );
    for trusted in [false, true] {
        set_trust(trusted);
        let scanned = scan(&f.roots);
        let setup = &scanned.report().tools[0].setups[0];
        let project = &setup.projects[0];
        let kinds = layerglass_core::rules::effective_kinds(setup, project);
        let rows = &kinds
            .iter()
            .find(|kind| kind.id == KindId::Hooks)
            .unwrap()
            .items;
        let outcome = |name: &str| {
            let item = rows
                .iter()
                .find(|row| {
                    hook(row)
                        .context
                        .as_ref()
                        .is_some_and(|ctx| ctx.name == name)
                })
                .unwrap();
            (item.source, hook(item).off)
        };
        assert_eq!(
            outcome("project-skill"),
            (
                Source::Project,
                (!trusted).then_some(HookOff::UnknownProjectHookTrust)
            )
        );
        assert_eq!(
            outcome("project-agent"),
            (
                Source::Project,
                (!trusted).then_some(HookOff::NeedsAgentTrust)
            )
        );
        assert_eq!(
            outcome("direct"),
            (Source::User, Some(HookOff::ComponentInactive))
        );
    }
}

#[test]
fn the_same_project_subagent_precedence_applies_to_its_hook() {
    let f = Fixture::new();
    f.system(
        "Library/Application Support/ClaudeCode/.claude/agents/helper.md",
        &frontmatter("helper", "Stop"),
    );
    f.home(".claude/agents/helper.md", &frontmatter("helper", "Stop"));
    f.home(
        "work/app/.claude/agents/helper.md",
        &frontmatter("helper", "Stop"),
    );
    f.home(
        ".claude.json",
        &format!(
            r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":true}}}}}}"#,
            f.path("work/app").display()
        ),
    );
    let scanned = scan(&f.roots);
    let setup = &scanned.report().tools[0].setups[0];
    let project = layerglass_core::rules::effective_kinds(setup, &setup.projects[0]);
    let rows = &project
        .iter()
        .find(|kind| kind.id == KindId::Hooks)
        .unwrap()
        .items;
    for (source, expected) in [
        (Source::Managed, None),
        (Source::Project, Some(HookOff::ComponentInactive)),
        (Source::User, Some(HookOff::ComponentInactive)),
    ] {
        let row = rows.iter().find(|row| row.source == source).unwrap();
        assert_eq!(hook(row).off, expected);
    }
}

#[test]
fn claude_hooks_resolve_only_their_own_directories() {
    let f = Fixture::new();
    f.home(".claude/run.sh", "echo ok");
    f.home(
        ".claude/settings.json",
        r#"{"hooks":{"Stop":[{"hooks":[
        {"type":"command","command":"sh $CODEX_HOME/run.sh"},
        {"type":"command","command":"sh $CLAUDE_CONFIG_DIR/run.sh"},
        {"type":"command","command":"sh $HOME/.claude/run.sh"}
    ]}]}}"#,
    );
    let s = scan(&f.roots);
    let items = hooks(s.report());
    let foreign = &hook(items[0]).uses;
    assert_eq!(foreign.len(), 1);
    assert_eq!(foreign[0].state, UseState::Unavailable);
    assert!(foreign[0].file.is_none());
    for item in &items[1..] {
        let uses = &hook(item).uses;
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].state, UseState::Found);
        assert_eq!(uses[0].text, "~/.claude/run.sh");
    }
}

#[test]
fn claude_plugin_hooks_use_only_claude_placeholders() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(".claude/plugins/installed_plugins.json", &serde_json::json!({"plugins":{"p@m":[{"scope":"user","installPath":f.path(root),"version":"1.0.0"}]}}).to_string());
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{"name":"p"}"#,
    );
    f.home(
        &format!("{root}/hooks/hooks.json"),
        r#"{"hooks":{"Stop":[{"hooks":[
        {"type":"command","command":"sh $PLUGIN_ROOT/run.sh"},
        {"type":"command","command":"sh","args":["${PLUGIN_ROOT}/run.sh"]},
        {"type":"command","command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/run.sh"]},
        {"type":"command","command":"sh","args":["${CLAUDE_PLUGIN_DATA}/state.sh"]}
    ]}]}}"#,
    );
    f.home(&format!("{root}/run.sh"), "echo ok");
    f.home(".claude/plugins/data/p-m/state.sh", "echo data");
    f.enable_plugin("p@m");
    let s = scan(&f.roots);
    let items = hooks(s.report());
    assert_eq!(items.len(), 4);
    for (item, state) in items.iter().zip([
        UseState::Unavailable,
        UseState::Unavailable,
        UseState::Found,
        UseState::Found,
    ]) {
        let uses = &hook(item).uses;
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].state, state);
        assert_eq!(uses[0].file.is_some(), state == UseState::Found);
    }
}

#[test]
fn claude_settings_and_servers_ignore_foreign_directories() {
    let f = Fixture::new();
    let root = ".claude/plugins/cache/m/p/1.0.0";
    f.home(".claude/plugins/installed_plugins.json", &serde_json::json!({"plugins":{"p@m":[{"scope":"user","installPath":f.path(root),"version":"1.0.0"}]}}).to_string());
    f.home(".claude/settings.json", r#"{"enabledPlugins":{"p@m":true},"statusLine":{"type":"command","command":"sh $CODEX_HOME/run.sh"}}"#);
    f.home(".claude/run.sh", "echo ok");
    f.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{"name":"p"}"#,
    );
    f.home(
        &format!("{root}/.mcp.json"),
        r#"{"foreign":{"command":"sh","args":["${CODEX_HOME}/run.sh"]}}"#,
    );
    f.home(&format!("{root}/.lsp.json"), r#"{
        "wrong":{"command":"sh","args":["${PLUGIN_ROOT}/run.sh"],"extensionToLanguage":{".rs":"rust"}},
        "right":{"command":"sh","args":["${CLAUDE_PLUGIN_DATA}/run.sh"],"extensionToLanguage":{".go":"go"}}
    }"#);
    f.home(&format!("{root}/run.sh"), "echo ok");
    f.home(".claude/plugins/data/p-m/run.sh", "echo data");
    let s = scan(&f.roots);
    let items = |kind| {
        &s.report().tools[0].setups[0]
            .kinds
            .iter()
            .find(|k| k.id == kind)
            .unwrap()
            .items
    };
    let status = items(KindId::Settings)
        .iter()
        .find(|i| i.name == "statusLine")
        .unwrap();
    let servers = items(KindId::CodeIntelligence);
    let language = |name| servers.iter().find(|i| i.name == name).unwrap();
    for row in [status, &items(KindId::Mcp)[0], language("wrong")] {
        assert_eq!(row.uses().len(), 1, "{}", row.name);
        assert_eq!(row.uses()[0].state, UseState::Unavailable, "{}", row.name);
    }
    assert_eq!(language("right").uses()[0].state, UseState::Found);
}

#[test]
fn project_and_local_hooks_do_not_read_external_link_targets() {
    for name in ["settings.json", "settings.local.json"] {
        let f = Fixture::new();
        let target = f.home("elsewhere/check.js", "private");
        f.link(&target, "repo/check.js");
        f.home(".claude.json",&serde_json::json!({"projects":{(f.path("repo").display().to_string()):{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
        f.home(
            &format!("repo/.claude/{name}"),
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"node ./check.js"}]}]}}"#,
        );
        let s = scan(&f.roots);
        let p = &s.report().tools[0].setups[0].projects[0];
        let item = p
            .kinds
            .iter()
            .find(|k| k.id == KindId::Hooks)
            .unwrap()
            .items
            .first()
            .unwrap();
        let usage = &hook(item).uses[0];
        assert!(usage.file.is_none());
        assert_eq!(
            usage.problem,
            Some(layerglass_core::model::ReferenceProblem::OutsideScope)
        );
    }
}

#[test]
fn project_hooks_can_read_local_scripts_and_linked_setup_scripts() {
    for name in ["settings.json", "settings.local.json"] {
        let f = Fixture::new();
        let target = f.home("dotfiles/hooks/check.sh", "setup");
        f.link(&target, ".claude/hooks/check.sh");
        f.home("repo/inside.sh", "project");
        f.home(".claude.json",&serde_json::json!({"projects":{(f.path("repo").display().to_string()):{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
        f.home(
            &format!("repo/.claude/{name}"),
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"sh ~/.claude/hooks/check.sh ./inside.sh"}]}]}}"#,
        );
        let s = scan(&f.roots);
        let p = &s.report().tools[0].setups[0].projects[0];
        let kind = p.kinds.iter().find(|k| k.id == KindId::Hooks).unwrap();
        let uses = &hook(&kind.items[0]).uses;
        assert_eq!(uses.len(), 2);
        assert!(uses.iter().all(|u| u.file.is_some()), "{uses:?}");
    }
}
