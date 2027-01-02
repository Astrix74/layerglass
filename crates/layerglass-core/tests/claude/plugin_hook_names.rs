//! Marketplace plugins with the same name register only one complete set of JSON hooks. The first
//! insertion of each plugin switch determines the order, which is recalculated for each project.
#![allow(clippy::disallowed_methods)] // Deletes only the temporary fixture's hook configuration.

use crate::fixtures::Fixture;
use layerglass_core::{model::*, rules, scan};

#[test]
fn a_plugin_without_hook_configuration_cannot_take_the_name_but_an_empty_configuration_can() {
    for empty in [false, true] {
        let fx = fixture(
            r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
            "{}",
            Some(r#"{"enabledPlugins":{"z@one":true}}"#),
        );
        let root = ".claude/plugins/cache/one/z/1";
        for file in ["hooks/hooks.json", "extra-hooks.json"] {
            std::fs::remove_file(fx.path(&format!("{root}/{file}"))).unwrap();
        }
        fx.home(
            &format!("{root}/.claude-plugin/plugin.json"),
            r#"{"name":"shared"}"#,
        );
        if empty {
            fx.home(&format!("{root}/hooks/hooks.json"), r#"{"hooks":{}}"#);
        }
        let read = scan(&fx.roots);
        assert_eq!(
            hook_states(&read.report().tools[0].setups[0].kinds, "a.py"),
            [empty.then_some(HookOff::PluginNameTaken); 2]
        );
    }
}

fn fixture(user: &str, project: &str, managed: Option<&str>) -> Fixture {
    let fx = Fixture::new();
    let mut records = serde_json::Map::new();
    for (name, market) in [("z", "one"), ("a", "two")] {
        let root = format!(".claude/plugins/cache/{market}/{name}/1");
        records.insert(
            format!("{name}@{market}"),
            serde_json::json!([{"scope":"user","installPath":fx.path(&root)}]),
        );
        fx.home(
            &format!("{root}/.claude-plugin/plugin.json"),
            r#"{"name":"shared","hooks":["./extra-hooks.json"]}"#,
        );
        for file in ["hooks/hooks.json", "extra-hooks.json"] {
            fx.home(&format!("{root}/{file}"), &serde_json::json!({"hooks":{"Stop":[{"hooks":[{"type":"command","command":format!("python3 ${{CLAUDE_PLUGIN_ROOT}}/scripts/{name}.py")}]}]}}).to_string());
        }
        fx.home(&format!("{root}/scripts/{name}.py"), "print('fixture')\n");
        fx.home(
            &format!("{root}/skills/brought/SKILL.md"),
            &format!("---\nname: {name}-skill\ndescription: Kept\n---\n"),
        );
    }
    fx.home(
        ".claude/plugins/installed_plugins.json",
        &serde_json::json!({"plugins":records}).to_string(),
    );
    fx.home(".claude/settings.json", user);
    fx.home("work/.claude/settings.json", project);
    fx.home(".claude.json", &serde_json::json!({"projects":{fx.path("work").display().to_string():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
    if let Some(managed) = managed {
        fx.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            managed,
        );
    }
    fx
}

fn hook_states(kinds: &[Kind], name: &str) -> Vec<Option<HookOff>> {
    kinds
        .iter()
        .find(|kind| kind.id == KindId::Hooks)
        .unwrap()
        .items
        .iter()
        .filter(|item| item.name.ends_with(name))
        .map(|item| match &item.detail {
            Detail::Hook(hook) => hook.off,
            _ => panic!(),
        })
        .collect()
}

#[test]
fn first_insertion_order_survives_project_overrides_duplicate_keys_and_administrator_priority() {
    for (user, project, managed, winner) in [
        (
            r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
            "{}",
            None,
            "z.py",
        ),
        (
            r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
            r#"{"enabledPlugins":{"a@two":true}}"#,
            None,
            "z.py",
        ),
        (
            r#"{"enabledPlugins":{"z@one":true,"a@two":true,"z@one":true}}"#,
            "{}",
            None,
            "z.py",
        ),
        (
            r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
            "{}",
            Some(r#"{"enabledPlugins":{"a@two":true}}"#),
            "a.py",
        ),
    ] {
        let fx = fixture(user, project, managed);
        let read = scan(&fx.roots);
        let setup = &read.report().tools[0].setups[0];
        let effective = rules::effective_kinds(setup, &setup.projects[0]);
        let loser = if winner == "z.py" { "a.py" } else { "z.py" };
        assert_eq!(hook_states(&effective, winner), [None, None]);
        assert_eq!(
            hook_states(&effective, loser),
            [
                Some(HookOff::PluginNameTaken),
                Some(HookOff::PluginNameTaken)
            ]
        );
        assert_eq!(
            effective
                .iter()
                .find(|kind| kind.id == KindId::Skills)
                .unwrap()
                .items
                .len(),
            2
        );
    }
}

#[test]
fn disabling_the_original_winner_in_a_project_allows_the_other_copy_to_register() {
    let fx = fixture(
        r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
        r#"{"enabledPlugins":{"z@one":false}}"#,
        None,
    );
    let read = scan(&fx.roots);
    let setup = &read.report().tools[0].setups[0];
    assert_eq!(
        hook_states(&setup.kinds, "a.py"),
        [
            Some(HookOff::PluginNameTaken),
            Some(HookOff::PluginNameTaken)
        ]
    );
    let effective = rules::effective_kinds(setup, &setup.projects[0]);
    assert_eq!(hook_states(&effective, "a.py"), [None, None]);
    assert!(hook_states(&effective, "z.py").is_empty());
}

#[test]
fn a_script_from_the_non_registering_copy_does_not_create_a_shared_mark() {
    let fx = fixture(
        r#"{"enabledPlugins":{"z@one":true,"a@two":true}}"#,
        "{}",
        None,
    );
    fx.home(
        ".codex/config.toml",
        &format!(
            "notify = [{:?}]\n",
            fx.path(".claude/plugins/cache/two/a/1/scripts/a.py")
                .to_str()
                .unwrap()
        ),
    );
    let read = scan(&fx.roots);
    let report = read.report();
    let script = report
        .files
        .iter()
        .find(|file| file.path.ends_with("scripts/a.py"))
        .unwrap();
    assert!(
        rules::shared_with(report, &[], None)
            .iter()
            .all(|shared| shared.file != script.id && shared.target != script.id)
    );
}

#[test]
fn an_implicit_dependency_with_unknown_order_does_not_get_a_guessed_hook_winner() {
    let fx = fixture(r#"{"enabledPlugins":{"z@one":true}}"#, "{}", None);
    fx.home(
        ".claude/plugins/cache/one/z/1/.claude-plugin/plugin.json",
        r#"{"name":"shared","dependencies":["a@two"]}"#,
    );
    let read = scan(&fx.roots);
    let kinds = &read.report().tools[0].setups[0].kinds;
    assert_eq!(
        hook_states(kinds, "z.py"),
        [Some(HookOff::UnknownPluginOrder)]
    );
    assert_eq!(
        hook_states(kinds, "a.py"),
        [
            Some(HookOff::UnknownPluginOrder),
            Some(HookOff::UnknownPluginOrder)
        ]
    );
}

#[test]
fn an_install_record_without_an_enabling_setting_does_not_load_components() {
    let fx = fixture("{}", "{}", None);
    let read = scan(&fx.roots);
    let setup = &read.report().tools[0].setups[0];
    assert!(
        setup
            .kinds
            .iter()
            .filter(|kind| matches!(kind.id, KindId::Skills | KindId::Hooks))
            .all(|kind| kind.items.is_empty())
    );
    assert!(setup.kinds.iter().find(|kind|kind.id == KindId::Plugins).unwrap().items.iter().all(|item| matches!(&item.detail,Detail::Plugin(plugin) if plugin.state == PluginState::NoSwitch)));
}
