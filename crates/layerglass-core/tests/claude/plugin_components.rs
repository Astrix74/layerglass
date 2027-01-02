//! A full scan exposes plugin components in details and settings. Original text, sources, and
//! handling of binary files stay consistent.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, FileState, Group, Item, KindId, Report, Shape};
use layerglass_core::scan;

fn plugin_file(fixture: &Fixture, name: &str, relative: &str, text: &str) {
    fixture.home(&format!(".claude/skills/{name}/{relative}"), text);
}

fn manifest(fixture: &Fixture, name: &str, extra: &str) {
    plugin_file(
        fixture,
        name,
        ".claude-plugin/plugin.json",
        &format!(r#"{{"name":"{name}"{extra}}}"#),
    );
}

fn items(report: &Report, kind: KindId) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|candidate| candidate.id == kind)
        .map(|kind| kind.items.iter().collect())
        .unwrap_or_default()
}

fn plugin<'a>(report: &'a Report, name: &str) -> &'a layerglass_core::model::Plugin {
    let item = items(report, KindId::Plugins)
        .into_iter()
        .find(|item| item.name == name)
        .expect("plugin");
    let Detail::Plugin(plugin) = &item.detail else {
        panic!("plugin detail")
    };
    plugin
}

#[test]
fn default_monitor_theme_and_complete_settings_values_keep_their_files() {
    let fixture = Fixture::new();
    manifest(&fixture, "tools", r#", "settings":{"agent":"inline"}"#);
    plugin_file(
        &fixture,
        "tools",
        "monitors/monitors.json",
        r#"[{"name":"logs","command":"echo logs","description":"Log output"}]"#,
    );
    plugin_file(
        &fixture,
        "tools",
        "themes/night.json",
        r##"{"name":"Night","base":"dark","overrides":{"claude":"#ffffff"}}"##,
    );
    plugin_file(
        &fixture,
        "tools",
        "settings.json",
        r#"{"agent":"reviewer","unsupported":{"api_key":"private-fixture-value"}}"#,
    );
    let scan = scan(&fixture.roots);
    let report = scan.report();
    let components = &plugin(report, "tools").components;
    let monitors = components
        .iter()
        .find(|field| field.name == "monitors")
        .expect("monitors");
    assert_eq!(monitors.value.shape, Shape::List);
    assert_eq!(monitors.value.count, 1);
    assert!(
        monitors
            .value
            .entries
            .iter()
            .any(|entry| entry.text == "Log output")
    );
    let file = &monitors
        .value
        .written
        .as_ref()
        .expect("monitor source")
        .file;
    assert!(
        report
            .files
            .iter()
            .find(|meta| &meta.id == file)
            .expect("metadata")
            .path
            .ends_with("monitors/monitors.json")
    );
    let settings = components
        .iter()
        .find(|field| field.name == "settings.json")
        .expect("all settings");
    assert!(
        settings
            .value
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("unsupported"))
    );
    let secret = settings
        .value
        .entries
        .iter()
        .find(|entry| entry.name.as_deref() == Some("api_key"))
        .expect("secret");
    assert!(secret.secret.is_some());
    assert_ne!(secret.text, "private-fixture-value");
    assert!(components.iter().any(|field| {
        field.name == "night.json"
            && field
                .value
                .entries
                .iter()
                .any(|entry| entry.text == "#ffffff")
    }));
}

#[test]
fn missing_default_files_are_not_listed_but_a_missing_declared_file_is() {
    let fixture = Fixture::new();
    manifest(&fixture, "plain", "");
    manifest(
        &fixture,
        "declared",
        r#", "experimental":{"monitors":"./watch/logs.json"}"#,
    );
    let scan = scan(&fixture.roots);
    let unread: Vec<_> = scan
        .report()
        .files
        .iter()
        .filter(|file| file.state == FileState::Unreadable)
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(unread, ["~/.claude/skills/declared/watch/logs.json"]);
}

#[test]
fn explicit_monitor_and_theme_locations_replace_defaults() {
    let fixture = Fixture::new();
    manifest(
        &fixture,
        "tools",
        r#", "experimental":{"monitors":"./custom/watch.json","themes":["./custom/colors.json"]}"#,
    );
    plugin_file(
        &fixture,
        "tools",
        "monitors/monitors.json",
        r#"[{"name":"ignored"}]"#,
    );
    plugin_file(
        &fixture,
        "tools",
        "custom/watch.json",
        r#"[{"name":"picked","command":"echo ready","description":"Ready"}]"#,
    );
    plugin_file(
        &fixture,
        "tools",
        "themes/ignored.json",
        r#"{"name":"Ignored"}"#,
    );
    plugin_file(
        &fixture,
        "tools",
        "custom/colors.json",
        r#"{"name":"Picked","base":"dark"}"#,
    );
    let scan = scan(&fixture.roots);
    let fields = &plugin(scan.report(), "tools").components;
    assert!(fields.iter().any(|field| field.name == "colors.json"));
    assert!(!fields.iter().any(|field| field.name == "ignored.json"));
    let monitors = fields
        .iter()
        .find(|field| field.name == "monitors")
        .expect("monitors");
    assert!(
        monitors
            .value
            .entries
            .iter()
            .any(|entry| entry.text == "picked")
    );
    assert!(
        !monitors
            .value
            .entries
            .iter()
            .any(|entry| entry.text == "ignored")
    );
}

#[test]
fn inline_monitors_keep_nested_values_and_experimental_precedes_legacy() {
    let fixture = Fixture::new();
    manifest(
        &fixture,
        "tools",
        r#", "monitors":[{"name":"legacy"}], "experimental":{"future":{"nested":[1,{"answer":"kept"}]},"monitors":[{"name":"inline","command":"echo ready","description":"Ready","when":"always"}]}"#,
    );
    let scan = scan(&fixture.roots);
    let future = plugin(scan.report(), "tools")
        .components
        .iter()
        .find(|field| field.name == "experimental.future")
        .unwrap();
    assert!(
        future
            .value
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("answer") && entry.text == "kept")
    );
    let fields = &plugin(scan.report(), "tools").components;
    let monitors = fields
        .iter()
        .filter(|field| field.name == "monitors")
        .collect::<Vec<_>>();
    assert_eq!(monitors.len(), 1);
    assert!(
        monitors[0]
            .value
            .entries
            .iter()
            .any(|entry| entry.text == "inline")
    );
    assert!(
        !monitors[0]
            .value
            .entries
            .iter()
            .any(|entry| entry.text == "legacy")
    );
    let source = monitors[0].value.written.as_ref().expect("source");
    assert!(
        scan.report()
            .files
            .iter()
            .find(|meta| meta.id == source.file)
            .expect("file")
            .path
            .ends_with("plugin.json")
    );
}

#[test]
fn binary_bin_files_keep_metadata_policy_and_text_scripts_stay_readable() {
    let fixture = Fixture::new();
    manifest(&fixture, "tools", "");
    fixture.bytes(
        ".claude/skills/tools/bin/native",
        b"\x7fELF\0binary-fixture",
    );
    plugin_file(
        &fixture,
        "tools",
        "bin/check",
        "#!/bin/sh\necho visible-script\n",
    );
    let scan = scan(&fixture.roots);
    let files = &scan.report().files;
    let binary = files
        .iter()
        .filter(|file| file.path.ends_with("/bin/native"))
        .collect::<Vec<_>>();
    assert_eq!(
        binary.len(),
        1,
        "folder traversal must reuse the metadata source"
    );
    assert_eq!(binary[0].state, FileState::Binary);
    assert!(
        scan.read_file(&binary[0].id)
            .expect("binary view")
            .text
            .is_empty()
    );
    fixture.home(".claude/skills/tools/bin/native", "plain text after scan");
    assert!(
        scan.read_file(&binary[0].id)
            .expect("same source policy")
            .text
            .is_empty()
    );
    let script = files
        .iter()
        .find(|file| file.path.ends_with("/bin/check"))
        .expect("text script");
    assert_eq!(script.state, FileState::Text);
    assert!(
        scan.read_file(&script.id)
            .expect("script")
            .text
            .contains("visible-script")
    );
}

#[test]
fn plugin_settings_keep_every_field_and_source_without_becoming_effective_settings() {
    let fixture = Fixture::new();
    for name in ["on", "off"] {
        manifest(
            &fixture,
            name,
            r#", "settings":{"agent":"inline","subagentStatusLine":{"command":"inline-status"}}"#,
        );
        plugin_file(
            &fixture,
            name,
            "settings.json",
            r#"{"agent":"from-file","model":"kept","custom":{"nested":[true,null]}}"#,
        );
    }
    fixture.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"off@skills-dir":false}}"#,
    );
    let scan = scan(&fixture.roots);
    assert!(
        items(scan.report(), KindId::Settings)
            .iter()
            .all(|item| { item.plugin.is_none() || item.group != Group::Settings })
    );
    for name in ["on", "off"] {
        let components = &plugin(scan.report(), name).components;
        let manifest = components
            .iter()
            .find(|field| field.name == "settings")
            .unwrap();
        assert!(
            manifest
                .value
                .entries
                .iter()
                .any(|entry| entry.name.as_deref() == Some("subagentStatusLine"))
        );
        let from_file = components
            .iter()
            .find(|field| field.name == "settings.json")
            .unwrap();
        assert!(
            from_file
                .value
                .entries
                .iter()
                .any(|entry| entry.name.as_deref() == Some("model") && entry.text == "kept")
        );
        assert!(from_file.value.entries.iter().any(|entry| entry.depth == 2
            && entry.shape == Shape::Literal
            && entry.text == "null"));
        let source = from_file.value.written.as_ref().unwrap();
        assert!(
            scan.report()
                .files
                .iter()
                .find(|file| file.id == source.file)
                .unwrap()
                .path
                .ends_with("/settings.json")
        );
    }
}

#[test]
fn enabled_plugin_themes_have_namespaced_settings_rows() {
    let fixture = Fixture::new();
    for name in ["on", "off"] {
        manifest(&fixture, name, "");
        plugin_file(
            &fixture,
            name,
            "themes/night.json",
            r#"{"name":"Night","base":"dark"}"#,
        );
    }
    fixture.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"off@skills-dir":false}}"#,
    );
    let scan = scan(&fixture.roots);
    let themes = items(scan.report(), KindId::Settings)
        .into_iter()
        .filter(|item| item.group == Group::Themes)
        .collect::<Vec<_>>();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0].name, "on:night");
    assert!(themes[0].plugin.is_some());
}

#[test]
fn plugin_settings_do_not_supply_or_override_the_project_agent() {
    let fixture = Fixture::new();
    fixture.home("work/app/marker", "project");
    fixture.home(".claude.json", &serde_json::json!({"projects":{fixture.path("work/app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
    manifest(&fixture, "tools", r#", "settings":{"agent":"inline"}"#);
    plugin_file(
        &fixture,
        "tools",
        "settings.json",
        r#"{"agent":"from-file"}"#,
    );
    let chosen = || {
        let scan = scan(&fixture.roots);
        scan.report().tools[0].setups[0].projects[0]
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .find(|key| key.key == "agent")
            .map(|key| key.value.as_ref().unwrap().text.clone())
    };
    assert_eq!(chosen(), None);
    fixture.home(".claude/settings.json", r#"{"agent":"personal"}"#);
    assert_eq!(chosen().as_deref(), Some("personal"));
}
