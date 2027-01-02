//! Project directory plugins are read only in the current directory under their own trust rules.
//! Each MCP server requires approval by its full name, including the plugin namespace.
// Deletes files only in temporary fixtures to create symbolic links.
#![allow(clippy::disallowed_methods)]

use super::*;

pub(super) fn project_items(report: &Report, name: &str, kind: KindId) -> Vec<Item> {
    let setup = &report.tools[0].setups[0];
    let project = setup
        .projects
        .iter()
        .find(|project| project.name == name)
        .unwrap();
    rules::effective_kinds(setup, project)
        .into_iter()
        .find(|found| found.id == kind)
        .unwrap()
        .items
}

pub(super) fn record(fx: &Fixture, own_trust: bool) {
    fx.home(".claude.json", &serde_json::json!({"projects":{
        fx.path("work").display().to_string():{"hasTrustDialogAccepted":true},
        fx.path("work/child").display().to_string():{"hasTrustDialogAccepted":own_trust,"lastSessionId":"fixture"}
    }}).to_string());
    fx.home("work/child/.claude/settings.json", "{}");
}

#[test]
fn repository_plugins_use_only_the_current_directory_and_need_its_own_trust() {
    for trusted in [false, true] {
        let fx = fixture("false");
        record(&fx, trusted);
        plugin(&fx, "work/.claude/skills/parent-pack", "parent-pack");
        plugin(&fx, "work/child/.claude/skills/repo-pack", "repo-pack");
        let scan = scan(&fx.roots);
        let plugins = project_items(scan.report(), "child", KindId::Plugins);
        assert!(!plugins.iter().any(|item| item.name == "parent-pack"));
        let found = plugins
            .iter()
            .find(|item| item.name == "repo-pack")
            .unwrap();
        assert!(
            matches!(&found.detail, Detail::Plugin(plugin) if plugin.state == if trusted { PluginState::On } else { PluginState::Untrusted })
        );
        let skills = project_items(scan.report(), "child", KindId::Skills);
        assert_eq!(
            skills.iter().any(|item| item.name == "repo-pack-skill"),
            trusted
        );
    }
}

#[test]
fn repository_mcp_approval_cannot_be_borrowed_from_a_short_name_or_another_plugin() {
    for approved in [
        "repo-pack-server",
        "plugin:other:repo-pack-server",
        "plugin:repo-pack:repo-pack-server",
    ] {
        let fx = fixture("false");
        record(&fx, true);
        fx.home(
            ".claude/settings.json",
            &serde_json::json!({"enabledMcpjsonServers":[approved]}).to_string(),
        );
        plugin(&fx, "work/child/.claude/skills/repo-pack", "repo-pack");
        let scan = scan(&fx.roots);
        let mcp = project_items(scan.report(), "child", KindId::Mcp);
        let found = mcp
            .iter()
            .find(|item| item.name == "repo-pack-server")
            .unwrap();
        assert!(
            matches!(&found.detail, Detail::McpServer(server) if server.off == if approved == "plugin:repo-pack:repo-pack-server" { None } else { Some(McpOff::NotApproved) })
        );
    }
}

#[test]
fn repository_mcp_cannot_read_an_external_configuration_even_through_a_symlink() {
    let fx = fixture("false");
    record(&fx, true);
    plugin(&fx, "work/child/.claude/skills/repo-pack", "repo-pack");
    let external = fx.home(
        "outside-mcp.json",
        r#"{"mcpServers":{"outside":{"command":"outside"}}}"#,
    );
    std::fs::remove_file(fx.path("work/child/.claude/skills/repo-pack/.mcp.json")).unwrap();
    fx.link(&external, "work/child/.claude/skills/repo-pack/.mcp.json");
    let scan = scan(&fx.roots);
    assert!(
        !project_items(scan.report(), "child", KindId::Mcp)
            .iter()
            .any(|item| item.name == "outside")
    );
}

#[test]
fn repository_monitor_fields_remain_visible_with_an_inactive_reason() {
    let fx = fixture("false");
    record(&fx, true);
    fx.home(
        "work/child/.claude/skills/repo-pack/.claude-plugin/plugin.json",
        r#"{"name":"repo-pack","monitors":[{"name":"watch","command":"echo monitor"}]}"#,
    );
    let scan = scan(&fx.roots);
    let plugins = project_items(scan.report(), "child", KindId::Plugins);
    let found = plugins
        .iter()
        .find(|item| item.name == "repo-pack")
        .unwrap();
    let Detail::Plugin(plugin) = &found.detail else {
        panic!()
    };
    assert!(plugin.components.iter().any(
        |field| field.name == "monitors" && field.ignored == Some(FieldOff::RepositoryMonitor)
    ));
}

#[test]
fn marketplace_policy_controls_directory_plugins_and_preserves_a_plain_root_skill() {
    for (policy, blocked) in [
        (r#"{"strictKnownMarketplaces":[]}"#, true),
        (
            r#"{"strictKnownMarketplaces":[{"source":"skills-dir"}]}"#,
            false,
        ),
        (r#"{"blockedMarketplaces":[{"source":"skills-dir"}]}"#, true),
    ] {
        let fx = fixture("false");
        fx.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            policy,
        );
        let scan = scan(&fx.roots);
        let plugins = items(scan.report(), KindId::Plugins);
        assert!(
            matches!(&named(&plugins,"dirpack").detail, Detail::Plugin(plugin) if plugin.state == if blocked { PluginState::Restricted } else { PluginState::On })
        );
        assert_eq!(
            items(scan.report(), KindId::Skills)
                .iter()
                .any(|item| item.name == "root-fallback" && item.source == Source::User),
            blocked
        );
    }
}

#[test]
fn a_project_can_enable_a_personal_directory_plugin_that_is_disabled_globally() {
    let fx = fixture("false");
    fx.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"dirpack@skills-dir":false}}"#,
    );
    fx.home(
        "work/.claude/settings.json",
        r#"{"enabledPlugins":{"dirpack@skills-dir":true}}"#,
    );
    let scan = scan(&fx.roots);
    let plugins = project_items(scan.report(), "work", KindId::Plugins);
    assert!(plugins.iter().any(|item| item.name == "dirpack"
        && matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == PluginState::On)));
    assert!(
        project_items(scan.report(), "work", KindId::Skills)
            .iter()
            .any(|item| item.name == "dirpack-skill")
    );
}

#[test]
fn worktree_directory_plugin_locations_stay_unknown_without_the_launch_surface() {
    let fx = fixture("false");
    record(&fx, true);
    fx.home(
        "work/.git/worktrees/child/gitdir",
        &fx.path("work/child/.git").display().to_string(),
    );
    fx.home("work/.git/worktrees/child/commondir", "../..\n");
    fx.home(
        "work/child/.git",
        &format!(
            "gitdir: {}\n",
            fx.path("work/.git/worktrees/child").display()
        ),
    );
    plugin(
        &fx,
        "work/child/.claude/skills/terminal-pack",
        "terminal-pack",
    );
    plugin(&fx, "work/.claude/skills/desktop-pack", "desktop-pack");
    fx.home(
        "work/child/.claude/skills/terminal-pack/.claude-plugin/plugin.json",
        r#"{"name":"terminal-pack","defaultEnabled":false}"#,
    );
    fx.home(
        "work/child/.claude/settings.json",
        r#"{"enabledPlugins":{"market@official":true}}"#,
    );
    fx.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"market@official":false}}"#,
    );
    fx.home(
        ".claude/plugins/cache/official/market/1/.claude-plugin/plugin.json",
        r#"{"name":"market","dependencies":["terminal-pack@skills-dir"]}"#,
    );
    let scan = scan(&fx.roots);
    let plugins = project_items(scan.report(), "child", KindId::Plugins);
    for name in ["terminal-pack", "desktop-pack"] {
        assert!(plugins.iter().any(|item| item.name == name && matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == PluginState::ContextUnknown)), "{name}");
    }
    assert!(!project_items(scan.report(), "child", KindId::Skills).iter().any(|item| ["terminal-pack-skill", "desktop-pack-skill"].contains(&item.name.as_str())));
}
