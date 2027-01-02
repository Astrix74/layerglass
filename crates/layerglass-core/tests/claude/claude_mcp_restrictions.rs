//! Verifies MCP source restrictions, managed overrides, and credential comparisons through the
//! public scan entry point. All files live in a temporary home folder.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Item, Kind, KindId, McpOff, Source, UseHow};
use layerglass_core::{rules, scan};
use serde_json::{Value, json};

fn servers(kinds: &[Kind]) -> Vec<&Item> {
    kinds
        .iter()
        .find(|kind| kind.id == KindId::Mcp)
        .unwrap()
        .items
        .iter()
        .collect()
}

fn off(item: &Item) -> Option<McpOff> {
    let Detail::McpServer(server) = &item.detail else {
        panic!("MCP")
    };
    server.off
}

fn plugin(f: &Fixture, folder: &str, name: &str, server: Value) {
    f.home(
        &format!("{folder}/.claude-plugin/plugin.json"),
        &json!({"name": name}).to_string(),
    );
    f.home(
        &format!("{folder}/.mcp.json"),
        &json!({name: server}).to_string(),
    );
}

#[test]
fn policy_command_matching_keeps_original_arguments_after_redaction() {
    for (actual, expected) in [
        ("policy-original-alpha", None),
        ("policy-original-beta", Some(McpOff::NotAllowed)),
    ] {
        let f = Fixture::new();
        f.home(".claude/settings.json", &json!({"allowedMcpServers":[{"serverCommand":["node","--api-key","policy-original-alpha"]}]}).to_string());
        f.home(
            ".claude.json",
            &json!({"mcpServers":{"fixture":{"command":"node","args":["--api-key",actual]}}})
                .to_string(),
        );
        let s = scan(&f.roots);
        assert_eq!(
            off(servers(&s.report().tools[0].setups[0].kinds)[0]),
            expected
        );
        assert!(
            !serde_json::to_string(s.report())
                .unwrap()
                .contains("policy-original")
        );
    }
}

#[test]
fn strict_plugin_policy_blocks_direct_sources_and_keeps_managed_and_marketplace_servers() {
    for (policy, direct_blocked, directory_blocked) in [
        (json!(true), true, true),
        (json!(["mcp"]), true, true),
        (json!(["hooks"]), false, true),
        (json!([]), false, false),
        (json!(["future-surface"]), false, false),
    ] {
        let f = Fixture::new();
        f.home(
            ".claude/settings.json",
            &json!({"enabledPlugins":{"market@m":true},"enableAllProjectMcpServers":true})
                .to_string(),
        );
        f.home(
            ".claude.json",
            &json!({
                "mcpServers":{"personal":{"command":"personal"}},
                "projects":{f.path("work/app").to_str().unwrap():{
                    "hasTrustDialogAccepted":true,"lastSessionId":"fixture",
                    "mcpServers":{"local":{"command":"local"}}
                }}
            })
            .to_string(),
        );
        f.home(
            "work/app/.mcp.json",
            &json!({"mcpServers":{"project":{"command":"project"}}}).to_string(),
        );
        f.system("Library/Application Support/ClaudeCode/managed-settings.json", &json!({
            "strictPluginOnlyCustomization":policy,
            "managedMcpServers":{"provided":{"type":"http","url":"https://provided.example/mcp"}}
        }).to_string());
        let market = ".claude/plugins/cache/m/market/1";
        plugin(&f, market, "market", json!({"command":"market"}));
        plugin(
            &f,
            ".claude/skills/directory",
            "directory",
            json!({"command":"directory"}),
        );
        f.home(
            ".claude/plugins/installed_plugins.json",
            &json!({"plugins":{"market@m":[{"scope":"user","installPath":f.path(market)}]}})
                .to_string(),
        );
        let s = scan(&f.roots);
        let setup = &s.report().tools[0].setups[0];
        let effective = rules::effective_kinds(setup, &setup.projects[0]);
        for item in servers(&effective) {
            let blocked = match item.name.as_str() {
                "personal" | "local" | "project" => direct_blocked,
                "directory" => directory_blocked,
                "provided" | "market" => false,
                other => panic!("unexpected server {other}"),
            };
            assert_eq!(
                off(item),
                blocked.then_some(McpOff::PluginOnly),
                "{policy} {}",
                item.name
            );
            if blocked {
                let control = item
                    .uses()
                    .iter()
                    .find(|used| {
                        used.how == UseHow::Switch && used.text == "strictPluginOnlyCustomization"
                    })
                    .unwrap();
                let file = s
                    .report()
                    .files
                    .iter()
                    .find(|file| Some(&file.id) == control.file.as_ref())
                    .unwrap();
                assert!(file.path.ends_with("managed-settings.json"));
            }
        }
        assert_eq!(
            servers(&effective).len(),
            if directory_blocked { 5 } else { 6 }
        );
        assert_eq!(
            servers(&effective)
                .iter()
                .any(|item| item.name == "directory"),
            !directory_blocked
        );
    }
}

#[test]
fn a_blocked_direct_server_does_not_create_a_shared_script_mark() {
    let f = Fixture::new();
    let script = f.home("shared/server.js", "console.log('fixture');\n");
    f.home(
        ".claude.json",
        &json!({"mcpServers":{"fixture":{"command":script}}}).to_string(),
    );
    f.system(
        "Library/Application Support/ClaudeCode/managed-settings.json",
        r#"{"strictPluginOnlyCustomization":["mcp"]}"#,
    );
    f.home(
        ".codex/config.toml",
        &format!("notify = [{:?}]\n", script.to_str().unwrap()),
    );
    let s = scan(&f.roots);
    assert_eq!(
        off(servers(&s.report().tools[0].setups[0].kinds)[0]),
        Some(McpOff::PluginOnly)
    );
    assert!(rules::shared_with(s.report(), &[], None).is_empty());
}

#[test]
fn user_settings_cannot_lock_mcp_sources() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{"strictPluginOnlyCustomization":true}"#,
    );
    f.home(
        ".claude.json",
        r#"{"mcpServers":{"fixture":{"command":"fixture"}}}"#,
    );
    let s = scan(&f.roots);
    assert_eq!(off(servers(&s.report().tools[0].setups[0].kinds)[0]), None);
}

#[test]
fn denied_administrator_definitions_keep_precedence_in_setup_and_project_views() {
    for exclusive in [false, true] {
        let f = Fixture::new();
        let denied_url = if exclusive {
            "https://exclusive.example/mcp"
        } else {
            "https://provided.example/mcp"
        };
        f.home(
            ".claude/settings.json",
            &json!({"deniedMcpServers":[{"serverUrl":denied_url}]}).to_string(),
        );
        f.home(
            ".claude.json",
            &json!({
                "mcpServers":{"fixture":{"command":"personal"}},
                "projects":{f.path("work/app").to_str().unwrap():{
                    "hasTrustDialogAccepted":true,"lastSessionId":"fixture",
                    "mcpServers":{"fixture":{"command":"local"}}
                }}
            })
            .to_string(),
        );
        f.system("Library/Application Support/ClaudeCode/managed-settings.json", &json!({"managedMcpServers":{"fixture":{"type":"http","url":"https://provided.example/mcp"}}}).to_string());
        if exclusive {
            f.system(
                "Library/Application Support/ClaudeCode/managed-mcp.json",
                &json!({"mcpServers":{"fixture":{"type":"http","url":denied_url}}}).to_string(),
            );
        }
        let s = scan(&f.roots);
        let setup = &s.report().tools[0].setups[0];
        let effective = rules::effective_kinds(setup, &setup.projects[0]);
        for kinds in [&setup.kinds, &effective] {
            let rows = servers(kinds);
            assert_eq!(
                rows.iter()
                    .filter(|item| item.source == Source::Managed)
                    .count(),
                1
            );
            assert!(rows.iter().all(|item| off(item).is_some()));
            assert_eq!(
                off(rows
                    .into_iter()
                    .find(|item| item.source == Source::Managed)
                    .unwrap()),
                Some(McpOff::Denied)
            );
        }
    }
}

#[test]
fn a_denied_provided_name_still_covers_a_plugin_at_its_url() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        &json!({"enabledPlugins":{"market@m":true},"deniedMcpServers":[{"serverName":"provided"}]})
            .to_string(),
    );
    f.system("Library/Application Support/ClaudeCode/managed-settings.json", &json!({"managedMcpServers":{"provided":{"type":"http","url":"https://provided.example/mcp"}}}).to_string());
    let market = ".claude/plugins/cache/m/market/1";
    plugin(
        &f,
        market,
        "market",
        json!({"type":"http","url":"https://provided.example/mcp"}),
    );
    f.home(
        ".claude/plugins/installed_plugins.json",
        &json!({"plugins":{"market@m":[{"scope":"user","installPath":f.path(market)}]}})
            .to_string(),
    );
    let s = scan(&f.roots);
    let rows = servers(&s.report().tools[0].setups[0].kinds);
    assert_eq!(
        off(rows
            .iter()
            .find(|item| item.source == Source::Managed)
            .unwrap()),
        Some(McpOff::Denied)
    );
    assert_eq!(
        off(rows
            .iter()
            .find(|item| item.source == Source::Plugin)
            .unwrap()),
        Some(McpOff::Replaced)
    );
}

#[test]
fn only_the_host_of_a_server_url_ignores_case() {
    for (suffix, other, expected) in [
        ("?channel=A", "?channel=a", None),
        ("#Name", "#name", None),
        ("/Path", "/path", None),
        ("?channel=a", "?channel=a", Some(McpOff::Overridden)),
    ] {
        let f = Fixture::new();
        f.home(
            ".claude/settings.json",
            r#"{"enabledPlugins":{"market@m":true}}"#,
        );
        f.home(".claude.json",&json!({"mcpServers":{"personal":{"type":"http","url":format!("https://EXAMPLE.org{suffix}")}}}).to_string());
        let market = ".claude/plugins/cache/m/market/1";
        plugin(
            &f,
            market,
            "market",
            json!({"type":"http","url":format!("https://example.org{other}")}),
        );
        f.home(
            ".claude/plugins/installed_plugins.json",
            &json!({"plugins":{"market@m":[{"scope":"user","installPath":f.path(market)}]}})
                .to_string(),
        );
        let s = scan(&f.roots);
        let rows = servers(&s.report().tools[0].setups[0].kinds);
        assert_eq!(
            off(rows.iter().find(|i| i.source == Source::Plugin).unwrap()),
            expected,
            "{suffix}"
        );
    }
}
