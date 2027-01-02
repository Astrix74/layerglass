//! Evaluates directory plugins with matching names together with their dependencies to determine
//! what loads. The "Source files" page must never mark a disabled manifest as effective.

use super::directories::{project_items, record};
use super::*;

#[test]
fn project_dependencies_reuse_a_personal_directory_plugins_actual_files() {
    let fx = fixture("false");
    fx.home(
        ".claude/skills/dirpack/.claude-plugin/plugin.json",
        r#"{"name":"dirpack","defaultEnabled":false}"#,
    );
    fx.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"market@official":false}}"#,
    );
    fx.home(
        ".claude/plugins/cache/official/market/1/.claude-plugin/plugin.json",
        r#"{"name":"market","dependencies":["dirpack@skills-dir"]}"#,
    );
    fx.home(
        "work/.claude/settings.json",
        r#"{"enabledPlugins":{"market@official":true}}"#,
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
fn personal_directory_plugins_win_project_copies_and_share_the_same_project_switch() {
    for enabled in [false, true] {
        let fx = fixture("false");
        plugin(&fx, "work/.claude/skills/dirpack", "dirpack");
        fx.home(
            "work/.claude/settings.json",
            &serde_json::json!({"enabledPlugins":{"dirpack@skills-dir":enabled}}).to_string(),
        );
        let scan = scan(&fx.roots);
        let plugins = project_items(scan.report(), "work", KindId::Plugins);
        let copies = plugins
            .iter()
            .filter(|item| item.name == "dirpack")
            .collect::<Vec<_>>();
        assert_eq!(copies.len(), 2);
        assert_eq!(copies.iter().filter(|item| matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == PluginState::On)).count(), usize::from(enabled));
        assert!(copies.iter().any(|item| item.source == Source::Project && matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == if enabled {PluginState::Shadowed} else {PluginState::Off})));
        let skills = project_items(scan.report(), "work", KindId::Skills);
        let brought = skills
            .iter()
            .filter(|item| item.name == "dirpack-skill")
            .collect::<Vec<_>>();
        assert_eq!(brought.len(), usize::from(enabled));
        if enabled {
            assert!(
                scan.report()
                    .files
                    .iter()
                    .any(|file| file.id == brought[0].file
                        && file.path.starts_with("~/.claude/skills/dirpack/"))
            );
        }
    }
}

#[test]
fn disabling_a_same_named_market_plugin_restores_the_personal_directory_plugin() {
    let fx = fixture("false");
    fx.home(
        ".claude/plugins/cache/official/market/1/.claude-plugin/plugin.json",
        r#"{"name":"dirpack"}"#,
    );
    fx.home(
        "work/.claude/settings.json",
        r#"{"enabledPlugins":{"market@official":false}}"#,
    );
    let scan = scan(&fx.roots);
    assert!(
        matches!(&named(&items(scan.report(),KindId::Plugins),"dirpack").detail, Detail::Plugin(plugin) if plugin.state == PluginState::Shadowed)
    );
    assert!(
        !items(scan.report(), KindId::Skills)
            .iter()
            .any(|item| item.name == "dirpack-skill")
    );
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
fn a_project_only_market_plugin_can_shadow_a_personal_directory_plugin() {
    let fx = fixture("false");
    fx.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"market@official":false}}"#,
    );
    fx.home(
        ".claude/plugins/cache/official/market/1/.claude-plugin/plugin.json",
        r#"{"name":"dirpack"}"#,
    );
    fx.home(
        "work/.claude/settings.json",
        r#"{"enabledPlugins":{"market@official":true}}"#,
    );
    let scan = scan(&fx.roots);
    let plugins = project_items(scan.report(), "work", KindId::Plugins);
    assert!(plugins.iter().any(|item| item.name == "dirpack" && matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == PluginState::Shadowed)));
    assert!(
        !project_items(scan.report(), "work", KindId::Skills)
            .iter()
            .any(|item| item.name == "dirpack-skill")
    );
}

#[test]
fn dependency_wakeup_cannot_bypass_repository_trust_and_loaded_manifests_match_the_state() {
    for trusted in [false, true] {
        let fx = fixture("false");
        record(&fx, trusted);
        plugin(&fx, "work/child/.claude/skills/dependency", "dependency");
        fx.home(
            "work/child/.claude/skills/dependency/.claude-plugin/plugin.json",
            r#"{"name":"dependency","defaultEnabled":false}"#,
        );
        // A trusted project plugin can activate a dependency. A marketplace plugin can request the
        // same dependency in an untrusted project, but it can't bypass the trust requirement.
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
            r#"{"name":"market","dependencies":["dependency@skills-dir"]}"#,
        );
        let scan = scan(&fx.roots);
        let plugins = project_items(scan.report(), "child", KindId::Plugins);
        assert!(plugins.iter().any(|item| item.name == "dependency" && matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == if trusted {PluginState::On} else {PluginState::Untrusted})));
        assert_eq!(
            project_items(scan.report(), "child", KindId::Skills)
                .iter()
                .any(|item| item.name == "dependency-skill"),
            trusted
        );
        let setup = &scan.report().tools[0].setups[0];
        let project = setup
            .projects
            .iter()
            .find(|project| project.name == "child")
            .unwrap();
        let manifest = scan
            .report()
            .files
            .iter()
            .find(|file| {
                file.path
                    .ends_with("work/child/.claude/skills/dependency/.claude-plugin/plugin.json")
            })
            .unwrap();
        assert_eq!(
            rules::effective_files(setup, project)
                .iter()
                .find(|file| file.file == manifest.id)
                .unwrap()
                .idle,
            !trusted
        );
    }
}
