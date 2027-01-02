//! Managed restrictions on plugin customization apply across kinds. The original fields and
//! disabled sources remain visible.

use crate::fixtures::Fixture;
use layerglass_core::{model::*, rules, scan};

fn fixture(policy: &str) -> Fixture {
    let fx = Fixture::new();
    fx.home("shared.py", "print('fixture')\n");
    fx.home(".claude.json", &serde_json::json!({
        "oauthAccount":{"organizationUuid":"org1","accountUuid":"acct1"},
        "mcpServers":{"personal-server":{"command":"personal-command"}},
        "projects":{fx.path("work").display().to_string():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}
    }).to_string());
    fx.home(".claude/settings.json", &serde_json::json!({
        "strictPluginOnlyCustomization":false, "enableAllProjectMcpServers":true,
        "enabledPlugins":{"market@official":true},
        "hooks":{"Stop":[{"hooks":[{"type":"command","command":format!("python3 {}",fx.path("shared.py").display())}]}]}
    }).to_string());
    fx.home("work/.claude/settings.json", r#"{"strictPluginOnlyCustomization":false,"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo project"}]}]}}"#);
    fx.system("Library/Application Support/ClaudeCode/managed-settings.json", &serde_json::json!({
        "strictPluginOnlyCustomization":serde_json::from_str::<serde_json::Value>(policy).unwrap(),
        "hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo admin"}]}]}
    }).to_string());
    let skill = "---\nname: personal\ndescription: Personal\nallowed-tools: Read\nhooks: {Stop: [{hooks: [{type: command, command: echo personal}]}]}\n---\nBody\n";
    fx.home(".claude/skills/personal/SKILL.md", skill);
    fx.home(
        ".claude/commands/legacy.md",
        "---\ndescription: Legacy\n---\nBody\n",
    );
    fx.home(
        ".claude/skills/synced/org1_acct1/downloaded/SKILL.md",
        "---\nname: synced-skill\ndescription: Synced\n---\nBody\n",
    );
    fx.home(
        "work/.claude/skills/project/SKILL.md",
        "---\nname: project\ndescription: Project\nallowed-tools: Read\n---\nBody\n",
    );
    fx.system(
        "Library/Application Support/ClaudeCode/.claude/skills/admin/SKILL.md",
        "---\nname: admin\ndescription: Admin\n---\nBody\n",
    );
    for (path, name) in [
        (".claude/agents/personal.md", "personal-agent"),
        ("work/.claude/agents/project.md", "project-agent"),
    ] {
        fx.home(
            path,
            &format!("---\nname: {name}\ndescription: Agent\nhooks: {{Stop: []}}\n---\nBody\n"),
        );
    }
    fx.system(
        "Library/Application Support/ClaudeCode/.claude/agents/admin.md",
        "---\nname: admin-agent\ndescription: Admin\n---\n",
    );
    let market = fx.path(".claude/plugins/cache/official/market/1");
    fx.home(
        ".claude/plugins/installed_plugins.json",
        &serde_json::json!({"version":2,"plugins":{
            "market@official":[{"scope":"user","version":"1","installPath":market}]
        }})
        .to_string(),
    );
    plugin(&fx, ".claude/plugins/cache/official/market/1", "market");
    plugin(&fx, ".claude/skills/dirpack", "dirpack");
    fx.home(
        ".claude/skills/dirpack/SKILL.md",
        "---\nname: root-fallback\ndescription: Root\n---\nBody\n",
    );
    fx
}

fn plugin(fx: &Fixture, root: &str, name: &str) {
    fx.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        &serde_json::json!({"name":name}).to_string(),
    );
    fx.home(
        &format!("{root}/skills/brought/SKILL.md"),
        &format!("---\nname: {name}-skill\ndescription: Plugin\n---\nBody\n"),
    );
    fx.home(
        &format!("{root}/agents/brought.md"),
        &format!("---\nname: {name}-agent\ndescription: Plugin\n---\nBody\n"),
    );
    fx.home(
        &format!("{root}/hooks/hooks.json"),
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo plugin"}]}]}}"#,
    );
    fx.home(&format!("{root}/.mcp.json"), &serde_json::json!({"mcpServers":{format!("{name}-server"):{"command":format!("{name}-command")}}}).to_string());
}

fn items(report: &Report, kind: KindId) -> Vec<&Item> {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|found| found.id == kind)
        .unwrap()
        .items
        .iter()
        .collect()
}

fn named<'a>(items: &[&'a Item], name: &str) -> &'a Item {
    items
        .iter()
        .copied()
        .find(|item| item.name == name)
        .unwrap_or_else(|| {
            panic!(
                "missing {name}: {:?}",
                items
                    .iter()
                    .map(|item| (&item.name, item.source))
                    .collect::<Vec<_>>()
            )
        })
}

#[test]
fn each_surface_blocks_its_sources_and_keeps_admin_and_market_plugins() {
    for (policy, skills, agents, hooks, mcp) in [
        ("true", true, true, true, true),
        ("false", false, false, false, false),
        ("[]", false, false, false, false),
        (r#"["unknown"]"#, false, false, false, false),
        (r#"["skills"]"#, true, false, false, false),
        (r#"["agents"]"#, false, true, false, false),
        (r#"["hooks"]"#, false, false, true, false),
        (r#"["mcp"]"#, false, false, false, true),
    ] {
        let fx = fixture(policy);
        let scan = scan(&fx.roots);
        let report = scan.report();
        let list = items(report, KindId::Skills);
        for name in ["personal", "legacy", "synced-skill"] {
            assert!(
                matches!(&named(&list,name).detail, Detail::Skill(skill) if skill.blocked_by_policy == skills),
                "{policy} {name}"
            );
            let item = named(&list, name);
            assert_eq!(
                report.tools[0].setups[0]
                    .files
                    .iter()
                    .find(|file| file.file == item.file)
                    .unwrap()
                    .idle,
                skills
            );
        }
        assert!(
            matches!(&named(&list,"admin").detail, Detail::Skill(skill) if !skill.blocked_by_policy)
        );
        let list = items(report, KindId::Subagents);
        assert!(
            matches!(&named(&list,"personal-agent").detail, Detail::Subagent(agent) if agent.skip == agents.then_some(AgentSkip::PluginOnly))
        );
        assert!(
            matches!(&named(&list,"admin-agent").detail, Detail::Subagent(agent) if agent.skip.is_none())
        );
        let personal_agent = named(&list, "personal-agent");
        assert_eq!(
            report.tools[0].setups[0]
                .files
                .iter()
                .find(|file| file.file == personal_agent.file)
                .unwrap()
                .idle,
            agents
        );
        let list = items(report, KindId::Hooks);
        assert!(list.iter().any(|item| item.source == Source::User && matches!(&item.detail, Detail::Hook(hook) if hook.off == hooks.then_some(HookOff::PluginOnly))));
        assert!(list.iter().any(|item| item.source == Source::Managed
            && matches!(&item.detail, Detail::Hook(hook) if hook.off.is_none())));
        let list = items(report, KindId::Mcp);
        assert!(
            matches!(&named(&list,"personal-server").detail, Detail::McpServer(server) if server.off == mcp.then_some(McpOff::PluginOnly))
        );
        let plugins = items(report, KindId::Plugins);
        let market = named(&plugins, "market");
        assert!(
            matches!(&market.detail, Detail::Plugin(plugin) if plugin.state == PluginState::On)
        );
        let directory = named(&plugins, "dirpack");
        let restricted = skills || agents || hooks || mcp;
        assert!(
            matches!(&directory.detail, Detail::Plugin(plugin) if plugin.state == if restricted { PluginState::Restricted } else { PluginState::On })
        );
        let components: Vec<_> = report.tools[0].setups[0]
            .kinds
            .iter()
            .flat_map(|kind| &kind.items)
            .filter(|item| item.plugin.as_ref() == Some(&directory.id))
            .collect();
        assert_eq!(components.is_empty(), restricted);
        if restricted && !skills {
            assert!(
                matches!(&named(&items(report,KindId::Skills),"root-fallback").detail, Detail::Skill(skill) if !skill.blocked_by_policy)
            );
        }
        let here = &report.tools[0].setups[0].projects[0];
        let kinds = rules::effective_kinds(&report.tools[0].setups[0], here);
        let project_skill = kinds
            .iter()
            .flat_map(|kind| &kind.items)
            .find(|item| item.name == "project")
            .unwrap();
        assert!(
            matches!(&project_skill.detail, Detail::Skill(skill) if skill.blocked_by_policy == skills)
        );
    }
}

#[test]
fn hook_locks_keep_skills_but_disable_their_hooks_and_non_fork_preapproval() {
    let fx = fixture(r#"["hooks"]"#);
    fx.home(".claude/skills/fork/SKILL.md", "---\nname: fork\ndescription: Fork\ncontext: fork\nallowed-tools: Read\nhooks: {Stop: []}\n---\nBody\n");
    let scan = scan(&fx.roots);
    let list = items(scan.report(), KindId::Skills);
    let Detail::Skill(personal) = &named(&list, "personal").detail else {
        panic!()
    };
    assert!(!personal.blocked_by_policy);
    assert!(
        personal
            .fields
            .iter()
            .filter(|field| matches!(field.name.as_str(), "hooks" | "allowed-tools"))
            .all(|field| field.ignored == Some(FieldOff::PluginOnly))
    );
    let Detail::Skill(fork) = &named(&list, "fork").detail else {
        panic!()
    };
    assert!(
        fork.fields
            .iter()
            .any(|field| field.name == "allowed-tools" && field.ignored.is_none())
    );
    assert!(
        fork.fields
            .iter()
            .any(|field| field.name == "hooks" && field.ignored == Some(FieldOff::PluginOnly))
    );
}

#[test]
fn a_blocked_hook_script_does_not_appear_as_shared_with_codex() {
    let fx = fixture(r#"["hooks"]"#);
    fx.home(".codex/config.toml", "[features]\nhooks = true\n");
    fx.home(".codex/hooks.json", &serde_json::json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":format!("python3 {}",fx.path("shared.py").display())}]}]}}).to_string());
    let scan = scan(&fx.roots);
    let script = scan
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("shared.py"))
        .unwrap();
    assert!(
        rules::shared_with(scan.report(), &[], None)
            .iter()
            .all(|shared| shared.file != script.id && shared.target != script.id)
    );
}

#[path = "claude_customization/directories.rs"]
mod directories;

#[path = "claude_customization/names.rs"]
mod names;
