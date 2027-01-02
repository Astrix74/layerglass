//! Project page labels count only effective keys. Both tools retain unused original values and
//! links to individual files.

use crate::fixtures::Fixture;
use layerglass_core::model::{ConfigIgnored, Scope, SettingExclusion, ToolId};
use layerglass_core::scan;

#[test]
fn project_count_keeps_shortcuts_and_out_of_scope_settings_out_of_merged_keys() {
    let f = Fixture::new();
    f.home(".claude.json", &serde_json::json!({"projects":{
        f.path("work/app").to_str().unwrap(): {"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}
    }}).to_string());
    f.home(
        ".claude/settings.json",
        r#"{"model":"user","language":"zh","effortLevel":"high","allowManagedHooksOnly":true}"#,
    );
    f.home("work/app/.claude/settings.json", r#"{"model":"project"}"#);
    f.home(
        ".claude/keybindings.json",
        r#"{"bindings":[{"context":"Chat","bindings":{"ctrl+e":"chat:externalEditor"}}]}"#,
    );
    let scan = scan(&f.roots);
    let settings = scan.report().tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    assert_eq!(settings.count, 3);
    assert_eq!(settings.merged.len(), 3);
    assert_eq!(
        settings
            .merged
            .iter()
            .find(|row| row.key == "model")
            .unwrap()
            .all
            .len(),
        2
    );
    assert!(settings.apart.iter().any(|id| {
        scan.report()
            .files
            .iter()
            .any(|file| &file.id == id && file.name == "keybindings.json")
    }));
    assert_eq!(settings.not_counted.len(), 1);
    assert_eq!(
        settings.not_counted[0].reason,
        SettingExclusion::Scope {
            allowed: vec![Scope::Managed]
        }
    );
}

#[test]
fn project_count_excludes_untrusted_rows_and_a_separately_selected_profile() {
    let f = Fixture::new();
    f.home(
        ".codex/config.toml",
        &format!(
            "model=\"user\"\n[projects.\"{}\"]\ntrust_level=\"untrusted\"\n",
            f.path("work/app").display()
        ),
    );
    f.home(".codex/review.config.toml", "model=\"profile\"\n");
    f.home(
        "work/app/.codex/config.toml",
        "model=\"project\"\nmodel_reasoning_effort=\"high\"\n",
    );
    let scan = scan(&f.roots);
    let setup = &scan
        .report()
        .tools
        .iter()
        .find(|tool| tool.id == ToolId::Codex)
        .unwrap()
        .setups[0];
    let settings = setup.projects[0].settings.as_ref().unwrap();
    assert_eq!(settings.count, 2);
    assert_eq!(settings.merged.len(), 2);
    assert_eq!(
        settings
            .merged
            .iter()
            .find(|key| key.key == "model")
            .unwrap()
            .value
            .as_ref()
            .unwrap()
            .text,
        "user"
    );
    let untrusted = scan
        .report()
        .files
        .iter()
        .find(|file| file.path.ends_with("work/app/.codex/config.toml"))
        .unwrap();
    assert!(!settings.apart.contains(&untrusted.id));
    assert_eq!(settings.not_counted.len(), 2);
    assert!(settings.not_counted.iter().all(|row| row.reason
        == SettingExclusion::Codex {
            reason: ConfigIgnored::Untrusted
        }));
    assert!(settings.apart.iter().any(|id| {
        scan.report()
            .files
            .iter()
            .any(|file| &file.id == id && file.name == "review.config.toml")
    }));
}
