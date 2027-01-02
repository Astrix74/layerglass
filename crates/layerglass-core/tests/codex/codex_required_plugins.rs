//! The global plugin switch in `requirements` governs plugins and their contents alike. Project
//! settings can't reenable plugins an administrator disabled.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId, PluginState, ToolId};
use layerglass_core::{rules, scan};

#[test]
fn a_disabled_uninstalled_plugin_keeps_its_switch_file_as_the_item_source() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        "[plugins.\"missing@local\"]\nenabled=true\n",
    );
    f.system("etc/codex/requirements.toml", "[features]\nplugins=false\n");
    let scanned = scan(&f.roots);
    let setup = &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    let item = &setup
        .kinds
        .iter()
        .find(|kind| kind.id == KindId::CodexPlugins)
        .expect("plugins")
        .items[0];
    assert!(matches!(&item.detail, Detail::Plugin(plugin) if plugin.state == PluginState::Off));
    assert!(
        scanned
            .report()
            .files
            .iter()
            .any(|file| file.id == item.file && file.path.ends_with("requirements.toml"))
    );
}

#[test]
fn a_required_plugin_feature_disables_the_plugin_with_the_real_switch_source() {
    let f = Fixture::new();
    f.home(".codex/config.toml", &format!("[features]\nplugins=true\n[plugins.\"example@local\"]\nenabled=true\n[projects.\"{}\"]\ntrust_level=\"trusted\"\n", f.path("work/app").display()));
    f.home("work/app/.codex/config.toml", "[features]\nplugins=true\n");
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/.codex-plugin/plugin.json",
        r#"{"name":"example"}"#,
    );
    f.home(
        ".codex/plugins/cache/local/example/1.0.0/skills/demo/SKILL.md",
        "---\nname: demo\ndescription: Demo\n---\n",
    );
    f.system("etc/codex/requirements.toml", "[features]\nplugins=false\n");
    let scanned = scan(&f.roots);
    let setup = &scanned
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .expect("Codex")
        .setups[0];
    for kinds in [
        setup.kinds.clone(),
        rules::effective_kinds(setup, &setup.projects[0]),
    ] {
        let item = &kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexPlugins)
            .expect("plugins")
            .items[0];
        let Detail::Plugin(plugin) = &item.detail else {
            panic!("plugin")
        };
        assert_eq!(plugin.state, PluginState::Off);
        let switch = plugin
            .switches
            .iter()
            .find(|use_| use_.text == "features.plugins = false")
            .expect("feature switch");
        let source = kinds
            .iter()
            .find(|kind| kind.id == KindId::CodexConfig)
            .expect("config")
            .items
            .iter()
            .find(|item| Some(&item.id) == switch.item.as_ref())
            .expect("source row");
        assert!(
            scanned
                .report()
                .files
                .iter()
                .any(|file| file.id == source.file && file.path.ends_with("requirements.toml"))
        );
        assert!(
            !kinds
                .iter()
                .filter(|kind| kind.id == KindId::CodexSkills)
                .flat_map(|kind| &kind.items)
                .any(|item| item.plugin.as_deref() == Some("example@local"))
        );
    }
}
