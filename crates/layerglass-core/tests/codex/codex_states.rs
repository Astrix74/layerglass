//! Checks why Codex items are disabled or their state is unknown. A normal scan preserves their
//! sources and keeps the items available for inspection.

use crate::fixtures::Fixture;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use layerglass_core::model::{Detail, HookOff, KindId, McpOff, MemoryOff, Setup, ToolId, UseHow};
use layerglass_core::{
    PreferenceKey, PreferenceValue, Preferences, Scan, rules, scan, scan_with_preferences,
};
use std::sync::Arc;

fn setup(scan: &Scan) -> &Setup {
    &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0]
}

#[test]
fn a_plugin_mcp_switch_keeps_the_project_configuration_as_its_source() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!(
        "[plugins.\"example@local\"]\nenabled = true\n[plugins.\"example@local\".mcp_servers.docs]\nenabled = true\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n", f.path("work/app").display()
    ));
    f.home(
        "work/app/.codex/config.toml",
        "[plugins.\"example@local\".mcp_servers.docs]\nenabled = false\n",
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/.codex-plugin/plugin.json",
        r#"{"name":"example"}"#,
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/mcp.json",
        r#"{"mcpServers":{"docs":{"command":"server"}}}"#,
    );
    let scanned = scan(&f.roots);
    let setup = setup(&scanned);
    let kinds = rules::effective_kinds(setup, &setup.projects[0]);
    let item = &kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexMcp)
        .expect("MCP")
        .items[0];
    let Detail::McpServer(server) = &item.detail else {
        panic!("server")
    };
    assert_eq!(server.off, Some(McpOff::PluginDisabled));
    let switch = server
        .uses
        .iter()
        .find(|use_| use_.how == UseHow::Switch)
        .expect("switch source");
    assert_eq!(
        switch.text,
        "plugins.example@local.mcp_servers.docs.enabled = false"
    );
    let source = scanned
        .report()
        .files
        .iter()
        .find(|file| Some(&file.id) == switch.file.as_ref())
        .expect("source file");
    assert!(source.path.ends_with("work/app/.codex/config.toml"));
    assert!(
        scanned
            .read_file(&source.id)
            .expect("config")
            .text
            .contains("enabled = false")
    );
    assert!(
        !scanned
            .read_file(&item.file)
            .expect("MCP file")
            .text
            .contains("enabled")
    );
    let secret_name = "sk-abcdefghijklmnopqrstuvwxyz1234567890";
    f.home(
        "work/app/.codex/config.toml",
        &format!("[plugins.\"example@local\".mcp_servers.\"{secret_name}\"]\nenabled = false\n"),
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/mcp.json",
        &format!("{{\"mcpServers\":{{\"{secret_name}\":{{\"command\":\"server\"}}}}}}"),
    );
    let masked = scan(&f.roots);
    assert!(!format!("{:?}", masked.report()).contains(secret_name));
}

#[test]
fn a_plugin_server_follows_the_written_switch_and_otherwise_its_own_default() {
    for (written, expected) in [
        ("", Some(McpOff::Disabled)),
        ("enabled = true\n", None),
        ("enabled = false\n", Some(McpOff::PluginDisabled)),
        ("startup_timeout_sec = 5\n", Some(McpOff::Disabled)),
    ] {
        let f = Fixture::new();
        f.home(
            ".codex/config.toml",
            &format!("[plugins.\"example@local\"]\nenabled = true\n[plugins.\"example@local\".mcp_servers.docs]\n{written}"),
        );
        f.home(
            ".codex/plugins/cache/local/example/1.0.0/.codex-plugin/plugin.json",
            r#"{"name":"example"}"#,
        );
        f.home(
            ".codex/plugins/cache/local/example/1.0.0/mcp.json",
            r#"{"mcpServers":{"docs":{"command":"server","enabled":false}}}"#,
        );
        let scanned = scan(&f.roots);
        let item = &setup(&scanned)
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexMcp)
            .expect("MCP")
            .items[0];
        let Detail::McpServer(server) = &item.detail else {
            panic!("server")
        };
        assert_eq!(server.off, expected, "{written}");
    }
}

#[test]
fn skipped_instruction_files_remain_visible_with_their_reason() {
    let f = Fixture::new();
    f.home("work/app/AGENTS.md", "# Project instruction\n");
    for (trusted, budget) in [(false, 32), (true, 0)] {
        f.home(
            ".codex/config.toml",
            &format!(
                "project_doc_max_bytes = {budget}\n[projects.\"{}\"]\ntrust_level = \"{}\"\n",
                f.path("work/app").display(),
                if trusted { "trusted" } else { "untrusted" }
            ),
        );
        let scanned = scan(&f.roots);
        let project = &setup(&scanned).projects[0];
        let instructions = project
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexInstructions)
            .expect("instructions");
        assert_eq!(instructions.items.len(), 1);
        let item = &instructions.items[0];
        let Detail::Memory(memory) = &item.detail else {
            panic!("memory")
        };
        assert_eq!(
            memory.off,
            Some(if trusted {
                MemoryOff::ByteLimit
            } else {
                MemoryOff::Untrusted
            })
        );
        assert!(item.lines.is_none());
        assert!(
            project
                .files
                .iter()
                .find(|file| file.file == item.file)
                .expect("listed file")
                .idle
        );
        assert!(
            scanned
                .read_file(&item.file)
                .expect("view")
                .text
                .contains("Project instruction")
        );
    }
}

#[test]
fn an_instruction_prefix_over_the_display_limit_still_uses_the_byte_budget() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "project_doc_max_bytes = 10\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            f.path("work/app").display()
        ),
    );
    let mut text = "# Included\n".to_owned();
    text.push_str(&"a".repeat(4 * 1024 * 1024));
    f.home("work/app/AGENTS.md", &text);
    f.home("work/app/.git/HEAD", "ref: refs/heads/main\n");
    let scanned = scan(&f.roots);
    let project = &setup(&scanned).projects[0];
    let instructions = project
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexInstructions)
        .expect("instructions");
    assert_eq!(instructions.items.len(), 1);
    let item = &instructions.items[0];
    assert!(matches!(&item.detail, Detail::Memory(memory) if memory.off.is_none()));
    assert_eq!(item.lines.expect("included lines").to, 1);
    f.home(
        ".codex/config.toml",
        &format!(
            "project_doc_max_bytes = {}\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            text.len(),
            f.path("work/app").display()
        ),
    );
    f.home("work/app/sub/AGENTS.md", "# Child\n");
    f.home(
        ".codex/archived_sessions/rollout-one.jsonl",
        &format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"cwd\":\"{}\"}}}}",
            f.path("work/app/sub").display()
        ),
    );
    let larger = scan(&f.roots);
    let child = setup(&larger)
        .projects
        .iter()
        .find(|project| project.path.ends_with("work/app/sub"))
        .expect("child");
    let instructions = child
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexInstructions)
        .expect("instructions");
    assert_eq!(instructions.items.len(), 2);
    assert!(
        matches!(&instructions.items[1].detail, Detail::Memory(memory) if memory.off == Some(MemoryOff::ByteLimit))
    );
}

struct RequiredPreference {
    text: String,
    forced: bool,
}

impl Preferences for RequiredPreference {
    fn read(&self, key: PreferenceKey) -> Option<PreferenceValue> {
        (key == PreferenceKey::CodexRequirements).then(|| PreferenceValue {
            value: Some(STANDARD.encode(&self.text)),
            forced: self.forced,
        })
    }
}

#[test]
fn unreadable_requirements_keep_mcp_and_hook_activation_unknown() {
    const VALID: &str =
        "[mcp_servers.docs.identity]\ncommand = \"server\"\n[features]\nhooks = true\n";
    const BROKEN: &str = "[features\nhooks = false\n";
    for (system, preference, forced) in [
        (BROKEN, VALID, true),
        (VALID, BROKEN, true),
        (VALID, BROKEN, false),
    ] {
        let f = Fixture::new();
        f.home(
            ".codex/config.toml",
            "[mcp_servers.docs]\ncommand = \"server\"\n",
        );
        f.home(
            ".codex/hooks.json",
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}"#,
        );
        f.system("etc/codex/requirements.toml", system);
        let scanned = scan_with_preferences(
            &f.roots,
            Arc::new(RequiredPreference {
                text: preference.to_owned(),
                forced,
            }),
        );
        let setup = setup(&scanned);
        let mcp = setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexMcp)
            .expect("MCP");
        let Detail::McpServer(server) = &mcp.items[0].detail else {
            panic!("server")
        };
        assert_eq!(server.off, forced.then_some(McpOff::UnknownRequirements));
        let hooks = setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexHooks)
            .expect("hooks");
        let Detail::Hook(hook) = &hooks.items[0].detail else {
            panic!("hook")
        };
        assert_eq!(hook.off, forced.then_some(HookOff::UnknownRequirements));
        let config = setup
            .kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexConfig)
            .expect("config");
        assert_eq!(config.unread.len(), 1);
        assert!(
            config
                .items
                .iter()
                .any(|item| item.name == "features.hooks")
        );
    }
}

#[test]
fn empty_requirements_are_valid_and_leave_unrestricted_items_enabled() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[mcp_servers.docs]\ncommand = \"server\"\n",
    );
    f.home(
        ".codex/hooks.json",
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"check"}]}]}}"#,
    );
    f.system("etc/codex/requirements.toml", "");
    let scanned = scan(&f.roots);
    for kind in &setup(&scanned).kinds {
        for item in &kind.items {
            match &item.detail {
                Detail::McpServer(server) => assert!(server.off.is_none()),
                Detail::Hook(hook) => assert!(hook.off.is_none()),
                _ => {}
            }
        }
    }
}
