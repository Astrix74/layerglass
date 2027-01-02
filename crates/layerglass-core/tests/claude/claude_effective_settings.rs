//! Claude's project settings list and readers use the same effective settings tree. Tests actual
//! sources, unreadable files, and IDs for complete values.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, FileOrigin, HookOff, KindId};
use layerglass_core::scan;

fn project(fx: &Fixture) {
    fx.home("work/app/marker.txt", "fixture");
    fx.home(".claude.json", &serde_json::json!({"projects":{fx.path("work/app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
}

#[test]
fn effective_values_keep_each_leaf_source_and_unique_destination_ids() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/settings.json",r#"{"modelSettings":{"one":{"effortLevel":"low"},"two":{"effortLevel":"high"}},"env":{"TOKEN":"secret-leaf-value"}}"#);
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"effortLevel":"medium","env":{"VISIBLE":"shown"}}"#,
    );
    let scan = scan(&fx.roots);
    let report = scan.report();
    let settings = report.tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    let models = settings
        .merged
        .iter()
        .find(|key| key.key == "modelSettings")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert!(models.written.is_none());
    assert!(
        models
            .entries
            .iter()
            .filter(|entry| entry.depth == 0)
            .all(|entry| entry.written.is_none())
    );
    let ids: std::collections::HashSet<_> = models.entries.iter().map(|entry| &entry.id).collect();
    assert_eq!(ids.len(), models.entries.len());
    let efforts: Vec<_> = models
        .entries
        .iter()
        .filter(|entry| entry.name.as_deref() == Some("effortLevel"))
        .collect();
    assert_eq!(efforts.len(), 2);
    for entry in efforts {
        assert_eq!(entry.text, "medium");
        let source = report
            .files
            .iter()
            .find(|file| file.id == entry.written.as_ref().unwrap().file)
            .unwrap();
        assert_eq!(source.path, "~/work/app/.claude/settings.json");
    }
    let env = settings
        .merged
        .iter()
        .find(|key| key.key == "env")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    let token = env
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some("TOKEN"))
        .unwrap();
    let written = token.written.as_ref().unwrap();
    let file = report
        .files
        .iter()
        .find(|file| file.id == written.file)
        .unwrap();
    assert_eq!(file.path, "~/.claude/settings.json");
    let view = scan.read_file(&file.id).unwrap();
    assert_eq!(
        scan.reveal_secret(&file.id, token.secret.unwrap(), &view.revision)
            .unwrap(),
        "secret-leaf-value"
    );
    assert!(
        !serde_json::to_string(report)
            .unwrap()
            .contains("secret-leaf-value")
    );
}

#[test]
fn unread_settings_remain_in_their_layer_and_hook_errors_remain_visible() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/settings.json", "{ broken");
    fx.home("work/app/.claude/settings.json", r#"{"model":"project"}"#);
    let scan = scan(&fx.roots);
    let setup = &scan.report().tools[0].setups[0];
    let personal = scan
        .report()
        .files
        .iter()
        .find(|file| file.path == "~/.claude/settings.json")
        .unwrap();
    let settings = setup.projects[0].settings.as_ref().unwrap();
    assert!(
        settings
            .layered
            .iter()
            .any(|layer| layer.file == personal.id)
    );
    assert!(!settings.apart.contains(&personal.id));
    assert!(
        setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::Hooks)
            .unwrap()
            .unread
            .contains(&personal.id)
    );
}

#[test]
fn plist_and_remote_policy_keep_sources_and_selected_hooks() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(".claude/remote-settings.json",r#"{"model":"remote","hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo remote"}]}]}}"#);
    fx.system("Library/Managed Preferences/com.anthropic.claudecode.plist",r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>model</key><string>mdm</string><key>env</key><dict><key>LOCAL</key><string>value</string></dict><key>hooks</key><dict><key>Stop</key><array><dict><key>hooks</key><array><dict><key>type</key><string>command</string><key>command</key><string>echo mdm</string></dict></array></dict></array></dict></dict></plist>"#);
    let scan = scan(&fx.roots);
    let setup = &scan.report().tools[0].setups[0];
    let settings = setup.projects[0].settings.as_ref().unwrap();
    assert_eq!(
        settings
            .merged
            .iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text,
        "remote"
    );
    let env = settings
        .merged
        .iter()
        .find(|key| key.key == "env")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    let file = &env.entries[0].written.as_ref().unwrap().file;
    assert!(matches!(
        scan.report()
            .files
            .iter()
            .find(|meta| meta.id == *file)
            .unwrap()
            .origin,
        FileOrigin::Plist
    ));
    let mdm = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::Hooks)
        .unwrap()
        .items
        .iter()
        .find(|item| item.name == "echo mdm")
        .unwrap();
    let Detail::Hook(hook) = &mdm.detail else {
        panic!("hook");
    };
    assert_eq!(hook.off, Some(HookOff::ManagedSource));
}

#[test]
fn an_invalid_managed_mcp_entry_does_not_replace_a_valid_personal_server() {
    let fx = Fixture::new();
    project(&fx);
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"managedMcpServers":{"tools":{"url":"https://invalid.test"}}}"#,
    );
    fx.home(".claude.json", &serde_json::json!({"mcpServers":{"tools":{"command":"tools"}},"projects":{fx.path("work/app").to_str().unwrap():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
    let scan = scan(&fx.roots);
    let setup = &scan.report().tools[0].setups[0];
    for kinds in [
        setup.kinds.clone(),
        layerglass_core::rules::effective_kinds(setup, &setup.projects[0]),
    ] {
        let personal = kinds
            .iter()
            .find(|kind| kind.id == KindId::Mcp)
            .unwrap()
            .items
            .iter()
            .find(|item| {
                item.name == "tools" && item.source == layerglass_core::model::Source::User
            })
            .unwrap();
        let Detail::McpServer(server) = &personal.detail else {
            panic!("server");
        };
        assert_eq!(server.off, None);
    }
}

#[test]
fn user_managed_preferences_use_the_injected_account_and_fall_back_after_read_errors() {
    let mut fx = Fixture::new();
    fx.roots.user_name = Some("fixture-account".to_owned());
    project(&fx);
    let plist = |model: &str| {
        format!(
            r#"<?xml version="1.0"?><plist version="1.0"><dict><key>model</key><string>{model}</string></dict></plist>"#
        )
    };
    fx.system(
        "Library/Managed Preferences/com.anthropic.claudecode.plist",
        &plist("device"),
    );
    fx.system(
        "Library/Managed Preferences/fixture-account/com.anthropic.claudecode.plist",
        &plist("account"),
    );
    let chosen = |fx: &Fixture| {
        let scan = scan(&fx.roots);
        scan.report().tools[0].setups[0].projects[0]
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text
            .clone()
    };
    assert_eq!(chosen(&fx), "account");
    fx.system(
        "Library/Managed Preferences/fixture-account/com.anthropic.claudecode.plist",
        "invalid",
    );
    assert_eq!(chosen(&fx), "device");
    fx.roots.user_name = Some("../fixture-account".to_owned());
    assert_eq!(chosen(&fx), "device");
}

#[test]
fn merged_model_lists_keep_file_order_and_the_first_duplicates_source() {
    let fx = Fixture::new();
    project(&fx);
    fx.home(
        ".claude/settings.json",
        r#"{"availableModels":["user","shared"],"fallbackModel":["user"]}"#,
    );
    fx.home(
        "work/app/.claude/settings.json",
        r#"{"availableModels":["project","shared"],"fallbackModel":["project"]}"#,
    );
    let scan = scan(&fx.roots);
    let report = scan.report();
    let settings = report.tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    let models = settings
        .merged
        .iter()
        .find(|row| row.key == "availableModels")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(
        models
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        ["user", "shared", "project"]
    );
    let file = &models.entries[1].written.as_ref().unwrap().file;
    assert_eq!(
        report
            .files
            .iter()
            .find(|source| source.id == *file)
            .unwrap()
            .path,
        "~/.claude/settings.json"
    );
    let fallback = settings
        .merged
        .iter()
        .find(|row| row.key == "fallbackModel")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(
        fallback
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        ["project"]
    );
}
