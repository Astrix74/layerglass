//! A real scan passes repaired managed values to readers and effective project settings. Original
//! lines and source files remain visible.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, HookOff, KindId, SettingExclusion, Shape, Source};
use layerglass_core::scan;

fn project(fx: &Fixture) {
    fx.home("work/app/marker.txt", "fixture");
    fx.home(".claude.json", &serde_json::json!({"projects":{fx.path("work/app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
}

#[test]
fn managed_hook_locks_and_project_values_share_the_repaired_boolean() {
    for raw in [
        serde_json::json!("true"),
        serde_json::json!("invalid"),
        serde_json::json!({}),
    ] {
        let fx = Fixture::new();
        project(&fx);
        fx.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            &serde_json::json!({"allowManagedHooksOnly":raw}).to_string(),
        );
        fx.home(
            ".claude/settings.json",
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo user"}]}]}}"#,
        );
        let snapshot = scan(&fx.roots);
        let setup = &snapshot.report().tools[0].setups[0];
        for kinds in [
            setup.kinds.clone(),
            layerglass_core::rules::effective_kinds(setup, &setup.projects[0]),
        ] {
            let hook = kinds
                .iter()
                .find(|kind| kind.id == KindId::Hooks)
                .unwrap()
                .items
                .iter()
                .find(|item| item.source == Source::User)
                .unwrap();
            let Detail::Hook(hook) = &hook.detail else {
                panic!("hook")
            };
            assert_eq!(hook.off, Some(HookOff::AllowManagedHooksOnly));
        }
        let settings = setup.projects[0].settings.as_ref().unwrap();
        let value = settings
            .merged
            .iter()
            .find(|row| row.key == "allowManagedHooksOnly")
            .unwrap()
            .value
            .as_ref()
            .unwrap();
        assert_eq!(value.shape, Shape::Literal);
        assert_eq!(value.text, "true");
        assert!(value.secret.is_none());
        let written = value.written.as_ref().unwrap();
        let original = snapshot.read_file(&written.file).unwrap();
        assert!(original.text.contains(&raw.to_string()));
        let raw_setting = setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::Settings)
            .unwrap()
            .items
            .iter()
            .find(|item| item.name == "allowManagedHooksOnly")
            .unwrap();
        let Detail::Setting(setting) = &raw_setting.detail else {
            panic!("setting")
        };
        assert_eq!(
            setting.value.shape,
            if raw.is_string() {
                Shape::String
            } else {
                Shape::Map
            }
        );
    }
}

#[test]
fn malformed_disable_all_hooks_keeps_managed_hooks_running() {
    let fx = Fixture::new();
    project(&fx);
    fx.system("Library/Application Support/ClaudeCode/managed-settings.json", r#"{"disableAllHooks":"true","hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo managed"}]}]}}"#);
    let snapshot = scan(&fx.roots);
    let setup = &snapshot.report().tools[0].setups[0];
    let hook = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::Hooks)
        .unwrap()
        .items
        .first()
        .unwrap();
    let Detail::Hook(hook) = &hook.detail else {
        panic!("hook")
    };
    assert!(hook.off.is_none());
    assert!(
        !setup.projects[0]
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .any(|row| row.key == "disableAllHooks")
    );
}

#[test]
fn repaired_lists_and_enum_values_keep_the_actual_source_and_hide_bad_secrets() {
    let fx = Fixture::new();
    project(&fx);
    let secret = "sk-ant-api03-abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdefghijklmnop";
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        &serde_json::json!({
            "allowedMcpServers": {"api_key": secret},
            "availableModelsMatch": "invalid",
            "allowedProviders": ["anthropic", false, "unknown"],
            "sandbox": {"enabled": "true", "allowUnsandboxedCommands": "invalid"},
            "env": {"TOKEN": secret}
        })
        .to_string(),
    );
    let snapshot = scan(&fx.roots);
    let report = snapshot.report();
    let settings = report.tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    let allow = settings
        .merged
        .iter()
        .find(|row| row.key == "allowedMcpServers")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(allow.shape, Shape::List);
    assert_eq!(allow.count, 0);
    assert!(allow.entries.is_empty());
    assert!(allow.text.is_empty());
    assert!(allow.secret.is_none());
    let file = &allow.written.as_ref().unwrap().file;
    assert!(
        report
            .files
            .iter()
            .find(|meta| meta.id == *file)
            .unwrap()
            .path
            .ends_with("managed-settings.json")
    );
    let matching = settings
        .merged
        .iter()
        .find(|row| row.key == "availableModelsMatch")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(matching.shape, Shape::String);
    assert_eq!(matching.text, "exact");
    assert_eq!(&matching.written.as_ref().unwrap().file, file);
    let providers = settings
        .merged
        .iter()
        .find(|row| row.key == "allowedProviders")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(providers.entries.len(), 1);
    assert_eq!(providers.entries[0].text, "anthropic");
    assert_eq!(&providers.entries[0].written.as_ref().unwrap().file, file);
    assert!(!serde_json::to_string(report).unwrap().contains(secret));
    assert!(!snapshot.read_file(file).unwrap().text.contains(secret));
}

#[test]
fn repaired_empty_allowlist_merges_without_claiming_one_source_for_the_container() {
    let fx = Fixture::new();
    project(&fx);
    fx.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"allowedHttpHookUrls":42}"#,
    );
    fx.home(
        ".claude/settings.json",
        r#"{"allowedHttpHookUrls":["https://user.test/*"]}"#,
    );
    let snapshot = scan(&fx.roots);
    let report = snapshot.report();
    let settings = report.tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    let urls = settings
        .merged
        .iter()
        .find(|row| row.key == "allowedHttpHookUrls")
        .unwrap()
        .value
        .as_ref()
        .unwrap();
    assert_eq!(urls.shape, Shape::List);
    assert!(urls.written.is_none());
    assert_eq!(urls.count, 1);
    assert_eq!(urls.entries[0].text, "https://user.test/*");
    let source = &urls.entries[0].written.as_ref().unwrap().file;
    assert_eq!(
        report
            .files
            .iter()
            .find(|meta| meta.id == *source)
            .unwrap()
            .path,
        "~/.claude/settings.json"
    );
}

#[test]
fn rejected_administrator_values_keep_their_reason_even_if_another_file_supplies_the_key() {
    let f = Fixture::new();
    project(&f);
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"disableAllHooks":"true","env":null,"permissions":{"allow":["Read"],"deny":42}}"#,
    );
    f.home(
        ".claude/settings.json",
        r#"{"disableAllHooks":false,"env":{"EDITOR":"vi"},"permissions":{"allow":["Write"]}}"#,
    );
    let snapshot = scan(&f.roots);
    let setup = &snapshot.report().tools[0].setups[0];
    let rows = &setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::Settings)
        .unwrap()
        .items;
    let settings = setup.projects[0].settings.as_ref().unwrap();
    for (key, reason) in [
        ("disableAllHooks", SettingExclusion::ManagedBoolean),
        ("env", SettingExclusion::ManagedNull),
        ("permissions.allow", SettingExclusion::InvalidRestriction),
        ("permissions.deny", SettingExclusion::ManagedValue),
    ] {
        let managed = rows
            .iter()
            .find(|item| item.name == key && item.source == Source::Managed)
            .unwrap();
        assert_eq!(
            settings
                .not_counted
                .iter()
                .find(|row| row.item == managed.id)
                .unwrap()
                .reason,
            reason
        );
        match settings.merged.iter().find(|row| row.key == key) {
            Some(row) => {
                let user = rows
                    .iter()
                    .find(|item| item.name == key && item.source == Source::User)
                    .unwrap();
                assert_eq!(row.winner, user.id);
                assert_eq!(row.all, [user.id.as_str()]);
            }
            None => assert_eq!(key, "permissions.deny"),
        }
    }
}

#[test]
fn a_personal_fallback_does_not_reinstate_a_setting_from_an_unselected_managed_source() {
    let f = Fixture::new();
    project(&f);
    f.home(".claude/remote-settings.json", r#"{"language":"en"}"#);
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"model":"from-file"}"#,
    );
    f.home(".claude/settings.json", r#"{"model":"personal"}"#);
    let snapshot = scan(&f.roots);
    let setup = &snapshot.report().tools[0].setups[0];
    let settings = setup.projects[0].settings.as_ref().unwrap();
    let selected = settings
        .merged
        .iter()
        .find(|row| row.key == "model")
        .unwrap();
    assert_eq!(selected.value.as_ref().unwrap().text, "personal");
    assert_eq!(selected.all, [selected.winner.as_str()]);
    let managed = setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::Settings)
        .unwrap()
        .items
        .iter()
        .find(|item| item.name == "model" && item.source == Source::Managed)
        .unwrap();
    assert!(
        settings
            .not_counted
            .iter()
            .any(|row| row.item == managed.id && row.reason == SettingExclusion::SourceNotSelected)
    );
}

#[test]
fn the_source_list_follows_managed_selection_and_keeps_cross_source_restrictions() {
    for merge in [false, true] {
        let fixture = Fixture::new();
        project(&fixture);
        let mut remote = serde_json::json!({
            "model": "top", "permissions": {"allow": ["Read"]},
            "allowedProviders": ["anthropic"], "apiKeyHelper": "top-helper"
        });
        if merge {
            remote["managedSourcesBehavior"] = serde_json::json!("merge");
        }
        fixture.home(".claude/remote-settings.json", &remote.to_string());
        fixture.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            r#"{"model":"other","permissions":{"allow":["Write"]},"allowedProviders":["bedrock"],"apiKeyHelper":"other-helper"}"#,
        );
        fixture.system(
            "Library/Application Support/ClaudeCode/managed-settings.d/10-team.json",
            r#"{"model":"team"}"#,
        );
        fixture.home(
            ".claude/settings.json",
            r#"{"permissions":{"allow":["Grep"]}}"#,
        );
        let snapshot = scan(&fixture.roots);
        let report = snapshot.report();
        let setup = &report.tools[0].setups[0];
        let settings = setup.projects[0].settings.as_ref().unwrap();
        let rows = &setup
            .kinds
            .iter()
            .find(|k| k.id == KindId::Settings)
            .unwrap()
            .items;
        for (key, name, counted) in [
            ("permissions.allow", "managed-settings.json", merge),
            ("permissions.allow", "settings.json", true),
            ("model", "managed-settings.json", merge),
            ("model", "10-team.json", merge),
            ("apiKeyHelper", "managed-settings.json", false),
            ("allowedProviders", "managed-settings.json", true),
            ("allowedProviders", "remote-settings.json", true),
        ] {
            let file = report.files.iter().find(|file| file.name == name).unwrap();
            let item = rows
                .iter()
                .find(|item| item.name == key && item.file == file.id)
                .unwrap();
            let merged = settings.merged.iter().find(|row| row.key == key).unwrap();
            assert!(merged.all.contains(&merged.winner));
            assert_eq!(
                merged.all.contains(&item.id),
                counted,
                "{key} in {name}, merge={merge}"
            );
            assert_eq!(
                settings
                    .not_counted
                    .iter()
                    .any(|row| row.item == item.id
                        && row.reason == SettingExclusion::SourceNotSelected),
                !counted,
                "{key} in {name}, merge={merge}"
            );
        }
        let allow = settings
            .merged
            .iter()
            .find(|row| row.key == "permissions.allow")
            .unwrap();
        assert_eq!(
            allow
                .value
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|entry| entry.text == "Write"),
            merge
        );
        assert_eq!(
            settings
                .merged
                .iter()
                .find(|row| row.key == "allowedProviders")
                .unwrap()
                .value
                .as_ref()
                .unwrap()
                .count,
            0
        );
    }
}
