use crate::fixtures::Fixture;
use layerglass_core::{
    model::{Detail, Group, Source},
    scan,
};
use serde_json::json;

fn header(name: &str, len: usize) -> String {
    let start = format!("name: {name}\ndescription: 测试\n#");
    format!(
        "---\n{start}{}\n---\n{}",
        "x".repeat(len - start.len() - 1),
        "b".repeat(70000)
    )
}

#[test]
fn only_project_and_plugin_headers_over_the_byte_limit_are_rejected() {
    for source in [
        Source::Project,
        Source::Plugin,
        Source::User,
        Source::Managed,
    ] {
        let f = Fixture::new();
        f.home("app/README", "test");
        f.enable_plugin("p@m");
        let plugin = ".claude/plugins/cache/m/p/1.0.0";
        f.home(
            ".claude/plugins/installed_plugins.json",
            &json!({"plugins":{"p@m":[{"scope":"user","installPath":f.path(plugin)}]}}).to_string(),
        );
        f.home(
            &format!("{plugin}/.claude-plugin/plugin.json"),
            r#"{"name":"p"}"#,
        );
        f.home(".claude.json",&json!({"projects":{f.path("app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
        for (name, len) in [("large", 65537), ("limit", 65536)] {
            let text = header(name, len);
            for path in [
                format!("skills/{name}/SKILL.md"),
                format!("commands/{name}.md"),
                format!("agents/{name}.md"),
            ] {
                let dir = match source {
                    Source::Project => "app/.claude",
                    Source::Plugin => plugin,
                    Source::User => ".claude",
                    _ => "Library/Application Support/ClaudeCode/.claude",
                };
                if source == Source::Managed {
                    f.system(&format!("{dir}/{path}"), &text);
                } else {
                    f.home(&format!("{dir}/{path}"), &text);
                }
            }
        }
        let scan = scan(&f.roots);
        let setup = &scan.report().tools[0].setups[0];
        let rows = setup
            .kinds
            .iter()
            .chain(&setup.projects[0].kinds)
            .flat_map(|k| &k.items)
            .collect::<Vec<_>>();

        for name in ["large", "limit"] {
            let rejected = matches!(source, Source::Project | Source::Plugin) && name == "large";
            let mut count = 0;
            for item in rows.iter().filter(|i| i.name == name && i.source == source) {
                let issue = match &item.detail {
                    Detail::Skill(s) => &s.diagnostic,
                    Detail::Subagent(a) => {
                        assert_eq!(a.skip.is_some(), rejected, "{source:?} {name}");
                        if rejected {
                            assert_eq!(
                                a.skip,
                                Some(layerglass_core::model::AgentSkip::HeaderTooLarge)
                            );
                        }
                        &a.diagnostic
                    }
                    _ => continue,
                };
                count += 1;
                assert_eq!(issue.is_some(), rejected, "{source:?} {name}");
                if let Some(issue) = issue {
                    assert_eq!(
                        issue.reason,
                        layerglass_core::model::DiagnosticReason::HeaderTooLarge
                    );
                    assert_eq!(issue.key, item.file);
                }
            }
            assert_eq!(
                count,
                if source == Source::Managed { 2 } else { 3 },
                "{source:?} {name}"
            );
        }
    }
}

#[test]
fn rejected_skill_does_not_replace_a_project_command_or_take_the_synced_name() {
    let f = Fixture::new();
    f.home(".claude.json",&json!({"oauthAccount":{"organizationUuid":"o","accountUuid":"a"},"projects":{f.path("app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}}}).to_string());
    f.home(
        ".claude/skills/synced/o_a/pdf/SKILL.md",
        "---\nname: pdf\n---\n",
    );
    f.home("app/.claude/skills/pdf/SKILL.md", &header("pdf", 65537));
    f.home("app/.claude/skills/build/SKILL.md", &header("build", 65537));
    f.home("app/.claude/commands/build.md", "run");
    let scan = scan(&f.roots);
    let p = &scan.report().tools[0].setups[0].projects[0];
    let command = p
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .find(|i| i.group == Group::Commands)
        .unwrap();
    assert!(
        matches!(&command.detail,Detail::Skill(s) if s.replaced_by.is_none() && s.command=="/build")
    );
    assert!(
        !p.restated
            .iter()
            .any(|i| i.source == Source::Synced && i.name == "pdf")
    );
}
