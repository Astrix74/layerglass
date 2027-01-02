//! When a project disables a plugin, the remaining items and references determine whether its
//! component files load.
#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, KindId};
use layerglass_core::{
    rules::{effective_files, effective_kinds, shared_with},
    scan,
};

fn project_with_plugin_theme(fixture: &Fixture, enabled: bool) -> PathBuf {
    let root = ".claude/plugins/cache/market/theme/1";
    fixture.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"theme@market":true}}"#,
    );
    fixture.home(
        ".claude/plugins/installed_plugins.json",
        &serde_json::json!({
            "plugins": {"theme@market": [{"scope": "user", "installPath": fixture.path(root)}]}
        })
        .to_string(),
    );
    fixture.home(
        &format!("{root}/.claude-plugin/plugin.json"),
        r#"{"name":"theme"}"#,
    );
    let theme = fixture.home(
        &format!("{root}/themes/paper.json"),
        r#"{"name":"Paper","base":"light","overrides":{}}"#,
    );
    fixture.home(
        ".claude.json",
        &serde_json::json!({
            "projects": {
                fixture.path("work/app").to_str().expect("path"): {
                    "hasTrustDialogAccepted": true, "lastSessionId": "fixture"
                }
            }
        })
        .to_string(),
    );
    fixture.home(
        "work/app/.claude/settings.json",
        &serde_json::json!({"enabledPlugins": {"theme@market": enabled}}).to_string(),
    );
    // Register the project with both tools so the test can check how the plugin switch affects
    // sharing in the project.
    fixture.home(
        ".codex/config.toml",
        &format!(
            "model = \"fixture\"\n[projects.{:?}]\ntrust_level = \"trusted\"\n",
            fixture.path("work/app")
        ),
    );
    fixture.link(&theme, ".codex/AGENTS.md");
    theme
}

#[test]
fn a_project_disabled_plugin_theme_stays_readable_without_counting_as_loaded() {
    for enabled in [false, true] {
        let fixture = Fixture::new();
        project_with_plugin_theme(&fixture, enabled);
        fixture.home(".claude/keybindings.json", "{}");
        let scan = scan(&fixture.roots);
        let setup = &scan.report().tools[0].setups[0];
        let project = &setup.projects[0];
        let kinds = effective_kinds(setup, project);
        let settings = kinds
            .iter()
            .find(|kind| kind.id == KindId::Settings)
            .expect("settings");
        assert_eq!(
            settings
                .items
                .iter()
                .any(|item| matches!(item.detail, Detail::Theme(_))),
            enabled
        );
        let theme = scan
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("themes/paper.json"))
            .expect("theme file");
        assert_eq!(settings.files.contains(&theme.id), enabled);
        let files = effective_files(setup, project);
        assert_eq!(
            files
                .iter()
                .find(|file| file.file == theme.id)
                .expect("theme in all files")
                .idle,
            !enabled
        );
        assert!(
            scan.read_file(&theme.id)
                .expect("theme text")
                .text
                .contains("Paper")
        );
        let empty = scan
            .report()
            .files
            .iter()
            .find(|file| file.path.ends_with("keybindings.json"))
            .expect("empty settings file");
        assert!(settings.files.contains(&empty.id));
        assert!(
            !files
                .iter()
                .find(|file| file.file == empty.id)
                .unwrap()
                .idle
        );
        assert!(!shared_with(scan.report(), &[], None).is_empty());
        assert_eq!(
            !shared_with(scan.report(), &[], Some(&project.id)).is_empty(),
            enabled
        );
    }
}

#[test]
fn a_disabled_plugin_file_stays_loaded_when_an_active_instruction_imports_it() {
    let fixture = Fixture::new();
    let theme = project_with_plugin_theme(&fixture, false);
    fixture.home(".claude/CLAUDE.md", &format!("@{}\n", theme.display()));
    let scan = scan(&fixture.roots);
    let setup = &scan.report().tools[0].setups[0];
    let project = &setup.projects[0];
    let kinds = effective_kinds(setup, project);
    let settings = kinds
        .iter()
        .find(|kind| kind.id == KindId::Settings)
        .expect("settings");
    let theme = scan
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("themes/paper.json"))
        .expect("theme file");
    assert!(!settings.files.contains(&theme.id));
    assert!(settings.items.iter().all(|item| item.file != theme.id));
    assert!(
        !effective_files(setup, project)
            .iter()
            .find(|file| file.file == theme.id)
            .expect("imported file")
            .idle
    );
    assert!(!shared_with(scan.report(), &[], Some(&project.id)).is_empty());
}

#[test]
fn a_theme_file_stays_loaded_while_another_plugin_provides_it() {
    let fixture = Fixture::new();
    let theme = project_with_plugin_theme(&fixture, false);
    let root = theme.parent().expect("themes").parent().expect("plugin");
    fixture.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"theme@market":true,"other@market":true}}"#,
    );
    fixture.home(
        ".claude/plugins/installed_plugins.json",
        &serde_json::json!({
            "plugins": {
                "theme@market": [{"scope": "user", "installPath": root}],
                "other@market": [{"scope": "user", "installPath": root}]
            }
        })
        .to_string(),
    );
    let scan = scan(&fixture.roots);
    let setup = &scan.report().tools[0].setups[0];
    let project = &setup.projects[0];
    let kinds = effective_kinds(setup, project);
    let settings = kinds
        .iter()
        .find(|kind| kind.id == KindId::Settings)
        .expect("settings");
    let theme = settings
        .items
        .iter()
        .find(|item| matches!(item.detail, Detail::Theme(_)))
        .expect("theme from enabled plugin");
    assert!(settings.files.contains(&theme.file));
    assert!(
        !effective_files(setup, project)
            .iter()
            .find(|file| file.file == theme.file)
            .expect("theme file")
            .idle
    );
    assert!(!shared_with(scan.report(), &[], Some(&project.id)).is_empty());
}
