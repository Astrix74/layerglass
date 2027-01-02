//! Combines effective personal sources with additions from a particular project. Resolves overrides
//! according to each tool's rules for duplicate names.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use std::path::PathBuf;

use crate::fixtures::Fixture;
use layerglass_core::model::{
    AgentSkip, Detail, Item, KindId, McpOff, MergeHow, PluginState, Source, ToolId,
};
use layerglass_core::rules::{effective_files, effective_kinds};
use layerglass_core::{Scan, scan};

/// Returns the merged items of this kind for the test project in the tool's first setup, including
/// entries retained to explain why they were skipped or disabled.
fn effective(s: &Scan, tool: ToolId, kind: KindId) -> Vec<Item> {
    let setup = &s
        .report()
        .tools
        .iter()
        .find(|t| t.id == tool)
        .expect("tool")
        .setups[0];
    assert_eq!(setup.projects.len(), 1, "one project");
    effective_kinds(setup, &setup.projects[0])
        .into_iter()
        .find(|k| k.id == kind)
        .map(|k| k.items)
        .unwrap_or_default()
}

fn by<'a>(items: &'a [Item], name: &str, source: Source) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name && i.source == source)
        .unwrap_or_else(|| panic!("no {name} from {source:?}"))
}

fn skip(item: &Item) -> Option<AgentSkip> {
    match &item.detail {
        Detail::Subagent(agent) => agent.skip,
        other => panic!("not a subagent: {other:?}"),
    }
}

fn off(item: &Item) -> Option<McpOff> {
    match &item.detail {
        Detail::McpServer(server) => server.off,
        other => panic!("not a server: {other:?}"),
    }
}

/// Registers ~/work/app in ~/.claude.json with optional fields for the project and the global
/// configuration.
fn claude_project(f: &Fixture, record: &str, top: &str) -> PathBuf {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".claude.json",
        &format!(
            r#"{{ {top} "projects": {{ "{}": {{ "hasTrustDialogAccepted": true, "lastSessionId": "s"{record} }} }} }}"#,
            dir.display()
        ),
    );
    dir
}

/// Creates a trusted Codex project at ~/work/app and inserts the given text before [projects] in
/// the personal configuration.
fn codex_project(f: &Fixture, user_config: &str) -> PathBuf {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".codex/config.toml",
        &format!(
            "{user_config}\n[projects.\"{}\"]\ntrust_level = \"trusted\"\n",
            dir.display()
        ),
    );
    dir
}

#[test]
fn a_projects_own_come_first_and_what_applies_everywhere_follows() {
    let f = Fixture::new();
    claude_project(
        &f,
        r#", "mcpServers": { "b": { "command": "node" } }"#,
        r#""mcpServers": { "a": { "command": "node" } },"#,
    );
    let s = scan(&f.roots);
    let names: Vec<String> = effective(&s, ToolId::ClaudeCode, KindId::Mcp)
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(names, ["b", "a"]);
    // When both sources read the same file, the list shows one row.
    let setup = &s.report().tools[0].setups[0];
    let files = effective_files(setup, &setup.projects[0]);
    let mut ids: Vec<&str> = files.iter().map(|f| f.file.as_str()).collect();
    let all = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all);
}

#[test]
fn a_projects_subagent_overrides_a_personal_one_of_the_same_name() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    let agent = "---\nname: rev\ndescription: Reviews\n---\n";
    f.home(".claude/agents/rev.md", agent);
    f.home("work/app/.claude/agents/rev.md", agent);
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::ClaudeCode, KindId::Subagents);
    assert_eq!(skip(by(&items, "rev", Source::Project)), None);
    assert_eq!(
        skip(by(&items, "rev", Source::User)),
        Some(AgentSkip::Overridden)
    );
}

#[test]
fn a_subagent_claude_code_skips_takes_nothing_from_one_of_its_name() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    f.home(
        ".claude/agents/rev.md",
        "---\nname: rev\ndescription: Reviews\n---\n",
    );
    // Claude Code skips unnamed declarations. Identify the retained explanatory row by its source
    // filename.
    f.home(
        "work/app/.claude/agents/rev.md",
        "---\ndescription: Reviews\n---\n",
    );
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::ClaudeCode, KindId::Subagents);
    assert_eq!(skip(by(&items, "rev", Source::User)), None);
    assert_eq!(
        skip(by(&items, "rev", Source::Project)),
        Some(AgentSkip::NoName)
    );
}

#[test]
fn a_codex_project_disables_the_merged_server_without_reactivating_a_lower_layer() {
    let f = Fixture::new();
    codex_project(&f, "[mcp_servers.same]\ncommand = \"a\"\n");
    f.home(
        "work/app/.codex/config.toml",
        "[mcp_servers.same]\ncommand = \"b\"\nenabled = false\n",
    );
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::Codex, KindId::CodexMcp);
    assert_eq!(
        off(by(&items, "same", Source::User)),
        Some(McpOff::Overridden)
    );
    assert_eq!(
        off(by(&items, "same", Source::Project)),
        Some(McpOff::Disabled)
    );
    assert!(items.iter().all(|item| off(item).is_some()));
}

#[test]
fn a_projects_codex_server_overrides_the_users_and_leaves_a_plugins_alone() {
    let f = Fixture::new();
    codex_project(
        &f,
        "[mcp_servers.same]\ncommand = \"a\"\n\n[plugins.\"p@market\"]\nenabled = true\n",
    );
    f.home(
        "work/app/.codex/config.toml",
        "[mcp_servers.same]\ncommand = \"b\"\n",
    );
    f.home(
        ".codex/plugins/cache/market/p/1.0.0/.codex-plugin/plugin.json",
        r#"{ "name": "p", "version": "1.0.0" }"#,
    );
    f.home(
        ".codex/plugins/cache/market/p/1.0.0/mcp.json",
        r#"{ "mcpServers": { "same": { "command": "x" } } }"#,
    );
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::Codex, KindId::CodexMcp);
    assert_eq!(off(by(&items, "same", Source::Project)), None);
    assert_eq!(
        off(by(&items, "same", Source::User)),
        Some(McpOff::Overridden)
    );
    assert_eq!(off(by(&items, "same", Source::Plugin)), None);
}

#[test]
fn an_item_reads_as_the_core_restated_it_for_the_project() {
    let f = Fixture::new();
    codex_project(&f, "");
    f.home(
        ".codex/skills/.system/skill-creator/SKILL.md",
        "---\nname: skill-creator\n---\n",
    );
    f.home(
        "work/app/.codex/config.toml",
        "[skills.bundled]\nenabled = false\n",
    );
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::Codex, KindId::CodexSkills);
    let Detail::Skill(skill) = &by(&items, "skill-creator", Source::User).detail else {
        panic!("not a skill");
    };
    assert_eq!(skill.visibility.as_deref(), Some("off"));
}

/// Registers plugin p@m for all projects with its own skill and sets the personal switch to the
/// supplied value.
fn claude_plugin(f: &Fixture, on: bool) {
    let cache = f.path(".claude/plugins/cache/m");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "p@m": [ {{ "scope": "user", "installPath": "{}/p/1.0.0", "version": "1.0.0" }} ] }} }}"#,
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/skills/from-plugin/SKILL.md",
        "---\nname: from-plugin\n---\n",
    );
    f.home(
        ".claude/settings.json",
        &format!(r#"{{ "enabledPlugins": {{ "p@m": {on} }} }}"#),
    );
}

#[test]
fn what_a_plugin_turned_off_here_brings_is_dropped_and_the_plugin_shows_off_with_why() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    claude_plugin(&f, true);
    f.home(".claude/skills/mine/SKILL.md", "---\nname: mine\n---\n");
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": false } }"#,
    );
    let s = scan(&f.roots);
    let skills: Vec<String> = effective(&s, ToolId::ClaudeCode, KindId::Skills)
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(skills, ["mine"]);
    let plugins = effective(&s, ToolId::ClaudeCode, KindId::Plugins);
    let Detail::Plugin(plugin) = &plugins[0].detail else {
        panic!("not a plugin");
    };
    assert_eq!(plugin.state, PluginState::Off);
    // The project switch takes precedence over the personal switch within that project.
    assert!(plugin.switches[0].text.contains("false"));
}

#[test]
fn a_plugin_only_the_project_turns_on_shows_the_projects_row() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    claude_plugin(&f, false);
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    let s = scan(&f.roots);
    let plugins = effective(&s, ToolId::ClaudeCode, KindId::Plugins);
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].source, Source::Project);
}

#[test]
fn a_projects_settings_merge_with_the_users_by_precedence() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    f.home(
        ".claude/settings.json",
        r#"{ "model": "opus", "permissions": { "allow": ["Read"] } }"#,
    );
    f.home(
        "work/app/.claude/settings.local.json",
        r#"{ "model": "sonnet", "permissions": { "allow": ["Bash(ls)"] } }"#,
    );
    let s = scan(&f.roots);
    let setup = &s.report().tools[0].setups[0];
    let merged = setup.projects[0].settings.as_ref().expect("settings");
    let layers: Vec<Source> = merged.layered.iter().map(|l| l.source).collect();
    assert_eq!(layers, [Source::Local, Source::User]);
    let key = |name: &str| {
        merged
            .merged
            .iter()
            .find(|k| k.key == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert_eq!(key("model").how, MergeHow::Wins);
    assert_eq!(key("model").value.as_ref().unwrap().text, "sonnet");
    assert_eq!(key("permissions.allow").how, MergeHow::Combined);
    assert_eq!(key("permissions.allow").value.as_ref().unwrap().count, 2);
    // The global configuration file still has its own file card.
    let global = s
        .report()
        .files
        .iter()
        .find(|f| f.path == "~/.claude.json")
        .expect("global");
    assert!(merged.apart.contains(&global.id));
}

#[test]
fn a_project_workflow_hides_a_personal_one_of_its_name_but_not_a_plugins() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    let cache = f.path(".claude/plugins/cache/m/p/1.0.0");
    f.home(
        ".claude/plugins/installed_plugins.json",
        &format!(
            r#"{{ "version": 2, "plugins": {{ "p@m": [ {{ "scope": "user", "installPath": "{}", "version": "1.0.0" }} ] }} }}"#,
            cache.display()
        ),
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/.claude-plugin/plugin.json",
        r#"{ "name": "p" }"#,
    );
    f.home(
        ".claude/plugins/cache/m/p/1.0.0/workflows/audit.js",
        "await agent('plugin')\n",
    );
    f.home(
        ".claude/settings.json",
        r#"{ "enabledPlugins": { "p@m": true } }"#,
    );
    f.home(".claude/workflows/audit.js", "await agent('mine')\n");
    f.home(
        "work/app/.claude/workflows/audit.js",
        "await agent('ours')\n",
    );
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::ClaudeCode, KindId::Workflows);
    let mut sources: Vec<Source> = items.iter().map(|i| i.source).collect();
    sources.sort_by_key(|s| format!("{s:?}"));
    assert_eq!(sources, [Source::Plugin, Source::Project]);
}

#[test]
fn a_file_the_project_only_links_to_is_read_when_the_setup_imports_it() {
    let f = Fixture::new();
    let dir = claude_project(&f, "", "");
    // Project instructions link to two files. Personal instructions also import one of them.
    f.home("shared.md", "# Shared\n");
    f.home("guide.md", "# Guide\n");
    std::fs::write(
        dir.join("CLAUDE.md"),
        "See [shared](~/shared.md) and [the guide](~/guide.md)\n",
    )
    .expect("write");
    f.home(".claude/CLAUDE.md", "@~/shared.md\n");
    let s = scan(&f.roots);
    let report = s.report();
    let setup = &report.tools[0].setups[0];
    let files = effective_files(setup, &setup.projects[0]);
    let linked = |path: &str| {
        let id = &report.files.iter().find(|m| m.path == path).expect(path).id;
        files.iter().find(|f| &f.file == id).expect(path).linked
    };
    // The guide has only an ordinary link. The personal CLAUDE.md imports the other file, so the
    // project should mark it as loaded.
    assert!(linked("~/guide.md"));
    assert!(!linked("~/shared.md"));
}

/// Finds the project record for ~/work/app among the locations registered in settings.
fn app(setup: &layerglass_core::model::Setup) -> &layerglass_core::model::Project {
    setup
        .projects
        .iter()
        .find(|p| p.path == "~/work/app")
        .expect("~/work/app")
}

/// Writes global and project settings and returns the merged result for ~/work/app. Replaces {app}
/// and {work} in the fixture with the project and parent directories, respectively.
fn merged_in(
    f: &Fixture,
    global: &str,
    project_settings_json: &str,
) -> layerglass_core::model::ProjectSettings {
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    f.home(
        ".claude.json",
        &global
            .replace("{app}", &dir.display().to_string())
            .replace("{work}", &f.path("work").display().to_string()),
    );
    f.home("work/app/.claude/settings.json", project_settings_json);
    let s = scan(&f.roots);
    let setup = &s.report().tools[0].setups[0];
    app(setup).settings.clone().expect("settings")
}

#[test]
fn a_projects_allow_rules_wait_until_the_folder_itself_is_trusted() {
    let settings =
        r#"{ "model": "sonnet", "permissions": { "allow": ["Bash(*)"], "deny": ["Read(.env)"] } }"#;
    let keys = |merged: &layerglass_core::model::ProjectSettings| -> Vec<String> {
        merged.merged.iter().map(|k| k.key.clone()).collect()
    };
    // Until the project is trusted, rules that grant permissions stay declared but have no effect.
    // Rules that restrict permissions can still take effect.
    let f = Fixture::new();
    let merged = merged_in(
        &f,
        r#"{ "projects": { "{app}": { "hasTrustDialogAccepted": false, "lastSessionId": "s" } } }"#,
        settings,
    );
    assert_eq!(keys(&merged), ["model", "permissions.deny"]);
    assert_eq!(merged.not_counted.len(), 1);
    // Check that the same restrictions apply when only the parent directory is trusted.
    let f = Fixture::new();
    let merged = merged_in(
        &f,
        r#"{ "projects": { "{work}": { "hasTrustDialogAccepted": true }, "{app}": { "lastSessionId": "s" } } }"#,
        settings,
    );
    assert_eq!(keys(&merged), ["model", "permissions.deny"]);
    // Rules granting permissions take effect once the project itself is trusted.
    let f = Fixture::new();
    let merged = merged_in(
        &f,
        r#"{ "projects": { "{app}": { "hasTrustDialogAccepted": true, "lastSessionId": "s" } } }"#,
        settings,
    );
    assert_eq!(
        keys(&merged),
        ["model", "permissions.allow", "permissions.deny"]
    );
    assert!(merged.not_counted.is_empty());
}

#[test]
fn a_projects_own_approval_of_its_servers_waits_until_the_folder_itself_is_trusted() {
    let f = Fixture::new();
    let dir = f.path("work/app");
    std::fs::create_dir_all(&dir).expect("dir");
    // Register trust only for the parent directory.
    f.home(
        ".claude.json",
        &format!(
            r#"{{ "projects": {{ "{}": {{ "hasTrustDialogAccepted": true }}, "{}": {{ "lastSessionId": "s" }} }} }}"#,
            f.path("work").display(),
            dir.display()
        ),
    );
    f.home(
        "work/app/.mcp.json",
        r#"{ "mcpServers": { "x": { "command": "node" } } }"#,
    );
    f.home(
        "work/app/.claude/settings.json",
        r#"{ "enableAllProjectMcpServers": true }"#,
    );
    let s = scan(&f.roots);
    let setup = &s.report().tools[0].setups[0];
    // The project page still shows the project as trusted and identifies the parent directory as
    // the source of trust.
    assert_eq!(app(setup).trust, Some(true));
    let items = effective_kinds(setup, app(setup))
        .into_iter()
        .find(|k| k.id == KindId::Mcp)
        .map(|k| k.items)
        .unwrap_or_default();
    assert_eq!(
        off(by(&items, "x", Source::Project)),
        Some(McpOff::NotApproved)
    );
}

#[test]
fn the_local_settings_file_waits_only_while_no_trust_covers_the_folder() {
    let local = r#"{ "permissions": { "allow": ["Bash(*)"] }, "enabledMcpjsonServers": ["x"] }"#;
    let setup = |global: &str| {
        let f = Fixture::new();
        let dir = f.path("work/app");
        std::fs::create_dir_all(&dir).expect("dir");
        f.home(
            ".claude.json",
            &global
                .replace("{app}", &dir.display().to_string())
                .replace("{work}", &f.path("work").display().to_string()),
        );
        f.home(
            "work/app/.mcp.json",
            r#"{ "mcpServers": { "x": { "command": "node" } } }"#,
        );
        f.home("work/app/.claude/settings.local.json", local);
        f
    };
    let look = |f: &Fixture| {
        let s = scan(&f.roots);
        let setup = &s.report().tools[0].setups[0];
        let kinds = effective_kinds(setup, app(setup));
        let merged = app(setup).settings.as_ref().expect("settings");
        let allowed = merged.merged.iter().any(|k| k.key == "permissions.allow");
        let mcp = &kinds
            .iter()
            .find(|k| k.id == KindId::Mcp)
            .expect("mcp")
            .items;
        (allowed, off(by(mcp, "x", Source::Project)))
    };
    // Without trust, local settings face the same restrictions as shared project settings.
    let f = setup(
        r#"{ "projects": { "{app}": { "hasTrustDialogAccepted": false, "lastSessionId": "s" } } }"#,
    );
    assert_eq!(look(&f), (false, Some(McpOff::NotApproved)));
    // In this case, local settings can take effect when only the parent directory is trusted.
    let f = setup(
        r#"{ "projects": { "{work}": { "hasTrustDialogAccepted": true }, "{app}": { "lastSessionId": "s" } } }"#,
    );
    assert_eq!(look(&f), (true, None));
}

#[test]
fn agents_sharing_a_name_in_one_tree_are_all_listed() {
    let f = Fixture::new();
    claude_project(&f, "", "");
    let agent = "---\nname: rev\ndescription: Reviews\n---\n";
    for path in ["a.md", "nested/b.md"] {
        f.home(&format!(".claude/agents/{path}"), agent);
    }
    let s = scan(&f.roots);
    let items = effective(&s, ToolId::ClaudeCode, KindId::Subagents);
    assert_eq!(items.len(), 2);
    for item in &items {
        assert_eq!(skip(item), Some(AgentSkip::SharedName));
    }
    for path in ["a.md", "nested/b.md"] {
        f.home(&format!("work/app/.claude/agents/{path}"), agent);
    }
    let items = effective(&scan(&f.roots), ToolId::ClaudeCode, KindId::Subagents);
    assert_eq!(items.len(), 4);
    for item in &items {
        if item.source == Source::Project {
            assert_eq!(skip(item), Some(AgentSkip::SharedName));
        } else {
            assert_eq!(skip(item), Some(AgentSkip::Overridden));
        }
    }
}
