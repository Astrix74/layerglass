//! Uses a real scan to check how MCP allow and deny lists affect the tool and project pages and
//! which source controls each decision.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Item, Kind, KindId, McpOff, Source, UseHow};
use layerglass_core::{rules, scan};
use serde_json::json;

fn server<'a>(kinds: &'a [Kind], source: Source, name: &str) -> &'a Item {
    kinds
        .iter()
        .find(|kind| kind.id == KindId::Mcp)
        .unwrap()
        .items
        .iter()
        .find(|item| item.source == source && item.name == name)
        .unwrap()
}

fn off(item: &Item) -> Option<McpOff> {
    let Detail::McpServer(server) = &item.detail else {
        panic!("MCP")
    };
    server.off
}

fn personal(settings: serde_json::Value, connection: serde_json::Value) -> Fixture {
    let f = Fixture::new();
    f.home(".claude/settings.json", &settings.to_string());
    f.home(
        ".claude.json",
        &json!({"mcpServers":{"fixture":connection}}).to_string(),
    );
    f
}

#[test]
fn denied_and_empty_allow_lists_apply_and_keep_their_source() {
    for (settings, expected, key) in [
        (
            json!({"deniedMcpServers":[{"serverName":"fixture"}]}),
            Some(McpOff::Denied),
            "deniedMcpServers",
        ),
        (
            json!({"allowedMcpServers":[]}),
            Some(McpOff::NotAllowed),
            "allowedMcpServers",
        ),
        (
            json!({"allowedMcpServers":[{"serverName":"other"}]}),
            Some(McpOff::NotAllowed),
            "allowedMcpServers",
        ),
    ] {
        let f = personal(json!({}), json!({"command":"fixture"}));
        f.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            &settings.to_string(),
        );
        let s = scan(&f.roots);
        let item = server(
            &s.report().tools[0].setups[0].kinds,
            Source::User,
            "fixture",
        );
        assert_eq!(off(item), expected);
        let control = item
            .uses()
            .iter()
            .find(|used| used.how == UseHow::Switch && used.text == key)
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

#[test]
fn exact_commands_override_name_allowances_and_deny_always_wins() {
    for (allowed, denied, expected) in [
        (json!([{"serverName":"fixture"}]), json!([]), None),
        (
            json!([{"serverName":"fixture"},{"serverCommand":["node","other.js"]}]),
            json!([]),
            Some(McpOff::NotAllowed),
        ),
        (
            json!([{"serverCommand":["node","fixture.js"]}]),
            json!([]),
            None,
        ),
        (
            json!([{"serverCommand":["node","fixture.js","--extra"]}]),
            json!([]),
            Some(McpOff::NotAllowed),
        ),
        (
            json!([{"serverCommand":["node","fixture.js"]}]),
            json!([{"serverName":"fixture"}]),
            Some(McpOff::Denied),
        ),
    ] {
        let f = personal(
            json!({"allowedMcpServers":allowed,"deniedMcpServers":denied}),
            json!({"command":"node","args":["fixture.js"]}),
        );
        let s = scan(&f.roots);
        assert_eq!(
            off(server(
                &s.report().tools[0].setups[0].kinds,
                Source::User,
                "fixture"
            )),
            expected
        );
    }
}

#[test]
fn url_rules_follow_host_case_path_case_and_port_rules() {
    for (pattern, address, permitted) in [
        (
            "https://MCP.EXAMPLE.COM/*",
            "https://mcp.example.com.:443/api",
            true,
        ),
        (
            "https://mcp.example.com",
            "https://mcp.example.com/api",
            true,
        ),
        (
            "https://mcp.example.com/*",
            "https://mcp.example.com:8443/api",
            false,
        ),
        (
            "https://mcp.example.com:*/*",
            "https://mcp.example.com:8443/api",
            true,
        ),
        (
            "https://*.example.com/*",
            "https://mcp.example.com:8443/api",
            true,
        ),
        ("https://*.example.com/*", "https://example.com/api", false),
        ("*://mcp.example.com/*", "http://mcp.example.com/api", true),
        (
            "*://mcp.example.com/*",
            "http://mcp.example.com:8443/api",
            false,
        ),
        (
            "https://mcp.example.com/API",
            "https://mcp.example.com/api",
            false,
        ),
        ("https://[::1]:*/*", "https://[::1]:8443/api", true),
        (
            "https://mcp.example.com/*",
            "https://mcp.example.com:00443/api",
            true,
        ),
        (
            "https://mcp.example.com:00443/*",
            "https://mcp.example.com/api",
            true,
        ),
        (
            "https://mcp.example.com/*",
            "https://mcp.example.com:/api",
            true,
        ),
        (
            "https://mcp.example.com:08443/*",
            "https://mcp.example.com:8443/api",
            true,
        ),
        (
            "https://[::1]/*",
            "https://[0:0:0:0:0:0:0:1]:00443/api",
            true,
        ),
    ] {
        let f = personal(
            json!({"allowedMcpServers":[{"serverUrl":pattern},{"serverName":"fixture"}]}),
            json!({"type":"http","url":address}),
        );
        let s = scan(&f.roots);
        assert_eq!(
            off(server(
                &s.report().tools[0].setups[0].kinds,
                Source::User,
                "fixture"
            )),
            (!permitted).then_some(McpOff::NotAllowed),
            "{pattern} {address}"
        );
    }
}

#[test]
fn runtime_variables_leave_identity_unknown_but_exact_names_can_deny() {
    for (settings, expected) in [
        (
            json!({"allowedMcpServers":[{"serverCommand":["${HOME}/bin/tool"]}]}),
            Some(McpOff::UnknownPolicy),
        ),
        (
            json!({"allowedMcpServers":[{"serverName":"fixture"}]}),
            None,
        ),
        (
            json!({"deniedMcpServers":[{"serverName":"fixture"}]}),
            Some(McpOff::Denied),
        ),
    ] {
        let f = personal(settings, json!({"command":"${HOME}/bin/tool"}));
        let s = scan(&f.roots);
        assert_eq!(
            off(server(
                &s.report().tools[0].setups[0].kinds,
                Source::User,
                "fixture"
            )),
            expected
        );
    }
}

#[test]
fn managed_servers_skip_allowances_but_keep_denials_and_variable_checks() {
    for (connection, denied, expected) in [
        (json!({"command":"fixture"}), false, None),
        (
            json!({"command":"fixture","env":{"TOKEN":"${TOKEN}"}}),
            false,
            None,
        ),
        (
            json!({"command":"${RUNNER}"}),
            false,
            Some(McpOff::NotAllowed),
        ),
        (json!({"command":"fixture"}), true, Some(McpOff::Denied)),
    ] {
        let f = personal(
            json!({"allowedMcpServers":[],"deniedMcpServers":if denied {json!([{"serverName":"fixture"}])} else {json!([])}}),
            json!({"command":"other"}),
        );
        f.system(
            "Library/Application Support/ClaudeCode/managed-mcp.json",
            &json!({"mcpServers":{"fixture":connection}}).to_string(),
        );
        let s = scan(&f.roots);
        assert_eq!(
            off(server(
                &s.report().tools[0].setups[0].kinds,
                Source::Managed,
                "fixture"
            )),
            expected
        );
    }
}

#[test]
fn project_lists_recompute_inherited_servers_and_their_sources() {
    for (base, own, expected) in [
        (
            json!({}),
            json!({"deniedMcpServers":[{"serverName":"fixture"}]}),
            Some(McpOff::Denied),
        ),
        (
            json!({"allowedMcpServers":[]}),
            json!({"allowedMcpServers":[{"serverName":"fixture"}]}),
            None,
        ),
    ] {
        let f = personal(base, json!({"command":"fixture"}));
        f.home("work/app/.claude/settings.json", &own.to_string());
        f.home(".claude.json", &json!({"mcpServers":{"fixture":{"command":"fixture"}},"projects":{f.path("work/app").to_str().unwrap():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
        let s = scan(&f.roots);
        let setup = &s.report().tools[0].setups[0];
        let kinds = rules::effective_kinds(setup, &setup.projects[0]);
        let item = server(&kinds, Source::User, "fixture");
        assert_eq!(off(item), expected);
        if expected.is_some() {
            let control = item
                .uses()
                .iter()
                .find(|used| used.how == UseHow::Switch)
                .unwrap();
            let file = s
                .report()
                .files
                .iter()
                .find(|file| Some(&file.id) == control.file.as_ref())
                .unwrap();
            assert!(file.path.ends_with("work/app/.claude/settings.json"));
        }
    }
}

#[test]
fn invalid_provided_servers_stay_visible_without_replacing_user_servers() {
    for connection in [
        json!({"type":"http","url":"http://example.com/mcp"}),
        json!({"type":"stdio","command":"fixture"}),
        json!({"type":"http","url":"https://example.com/mcp","env":{}}),
        json!({"type":"http","url":"https://example.com/${ENDPOINT}"}),
        json!({"type":"http","url":"https://[not-an-ip]/mcp"}),
        json!({"type":"http","url":"https://[::1/mcp"}),
        json!({"type":"http","url":"https://example.com:65536/mcp"}),
        json!({"type":"http","url":"https://example.com:*/mcp"}),
    ] {
        let f = personal(json!({}), json!({"command":"fixture"}));
        f.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            &json!({"managedMcpServers":{"fixture":connection}}).to_string(),
        );
        let s = scan(&f.roots);
        let kinds = &s.report().tools[0].setups[0].kinds;
        assert_eq!(
            off(server(kinds, Source::Managed, "fixture")),
            Some(McpOff::InvalidManaged)
        );
        assert_eq!(off(server(kinds, Source::User, "fixture")), None);
    }
}
