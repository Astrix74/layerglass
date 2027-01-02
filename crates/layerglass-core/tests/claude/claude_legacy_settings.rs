use crate::fixtures::Fixture;
use layerglass_core::{
    NoPreferences, PreviewDirectory,
    model::{Detail, Scope, SettingExclusion, Source},
    scan, scan_with_preview,
};
use serde_json::json;
use std::sync::Arc;

fn legacy(f: &Fixture) {
    f.home("app/README", "test");
    f.home(".claude.json",&json!({"projects":{f.path("app").to_str().unwrap():{"lastSessionId":"fixture","hasTrustDialogAccepted":true}},
 "respectGitignore":false,"showTurnDuration":true,"terminalProgressBarEnabled":true,"theme":"dark","verbose":true,
 "teammateMode":"auto","agentPushNotifEnabled":false,"inputNeededNotifEnabled":true,"preferredNotifChannel":"auto","remoteControlAtStartup":true,
 "autoConnectIde":true,"model":"ignored","workflowSizeGuideline":true,"disableAllHooks":true}).to_string());
}

#[test]
fn only_documented_legacy_keys_join_settings_on_the_same_card() {
    let f = Fixture::new();
    legacy(&f);
    let scan = scan(&f.roots);
    let setup = &scan.report().tools[0].setups[0];
    let settings = setup.projects[0].settings.as_ref().unwrap();
    let rows = setup
        .kinds
        .iter()
        .flat_map(|k| &k.items)
        .filter(|i| matches!(i.detail, Detail::Setting(_)))
        .collect::<Vec<_>>();
    let card = &rows
        .iter()
        .find(|i| i.name == "autoConnectIde")
        .unwrap()
        .file;
    assert_eq!(rows.len(), 11);
    assert_eq!(settings.merged.len(), 10);
    assert!(settings.not_counted.is_empty());
    for (key, value) in [
        ("respectGitignore", "false"),
        ("showTurnDuration", "true"),
        ("terminalProgressBarEnabled", "true"),
        ("theme", "dark"),
        ("verbose", "true"),
        ("teammateMode", "auto"),
        ("agentPushNotifEnabled", "false"),
        ("inputNeededNotifEnabled", "true"),
        ("preferredNotifChannel", "auto"),
        ("remoteControlAtStartup", "true"),
    ] {
        let row = rows.iter().find(|i| i.name == key).unwrap();
        assert_eq!(&row.file, card);
        assert!(matches!(&row.detail,Detail::Setting(s) if s.only_in.is_empty()));
        let m = settings.merged.iter().find(|m| m.key == key).unwrap();
        assert_eq!(m.value.as_ref().unwrap().text, value);
        assert_eq!(m.winner, row.id);
        assert_eq!(
            &m.value.as_ref().unwrap().written.as_ref().unwrap().file,
            card
        );
    }
}

#[test]
fn every_settings_layer_overrides_legacy_unless_the_project_turns_on_remote_control() {
    for source in [
        Source::User,
        Source::Managed,
        Source::Project,
        Source::Local,
    ] {
        for enabled in [true, false] {
            let f = Fixture::new();
            legacy(&f);
            let content = json!({"theme":"light","remoteControlAtStartup":enabled}).to_string();
            match source {
                Source::User => f.home(".claude/settings.json", &content),
                Source::Managed => f.system(
                    "Library/Application Support/ClaudeCode/managed-settings.json",
                    &content,
                ),
                Source::Project => f.home("app/.claude/settings.json", &content),
                _ => f.home("app/.claude/settings.local.json", &content),
            };
            let scan = scan(&f.roots);
            let setup = &scan.report().tools[0].setups[0];
            let project = &setup.projects[0];
            let settings = project.settings.as_ref().unwrap();
            for key in ["theme", "remoteControlAtStartup"] {
                let m = settings.merged.iter().find(|m| m.key == key).unwrap();
                let global = setup
                    .kinds
                    .iter()
                    .flat_map(|k| &k.items)
                    .find(|i| {
                        i.name == key
                            && scan
                                .report()
                                .files
                                .iter()
                                .any(|meta| meta.id == i.file && meta.path == "~/.claude.json")
                    })
                    .unwrap();
                assert_eq!(m.all.last(), Some(&global.id));
                assert_eq!(
                    m.value.as_ref().unwrap().text,
                    if key == "theme" {
                        "light".to_owned()
                    } else {
                        enabled.to_string()
                    }
                );

                let ordinary = setup
                    .kinds
                    .iter()
                    .chain(&project.kinds)
                    .flat_map(|k| &k.items)
                    .find(|i| i.name == key && i.file != global.file)
                    .unwrap();
                if key == "remoteControlAtStartup"
                    && enabled
                    && matches!(source, Source::Project | Source::Local)
                {
                    assert_eq!(m.winner, global.id);
                    assert!(settings.not_counted.iter().any(|r| r.item == ordinary.id
                        && r.reason
                            == SettingExclusion::Scope {
                                allowed: vec![Scope::User, Scope::Managed]
                            }));
                    continue;
                }
                assert_eq!(m.all, [ordinary.id.clone(), global.id.clone()]);
                assert_eq!(m.winner, ordinary.id);
            }
        }
    }
}

#[test]
fn broken_global_file_does_not_invalidate_personal_settings() {
    let f = Fixture::new();
    f.home(".claude.json", "{");
    f.home(".claude/settings.json", r#"{"theme":"light"}"#);
    f.home("app/README", "test");
    let preview = PreviewDirectory::open(&f.path("app"), &f.roots).unwrap();
    let scan = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&preview), |_| {});
    let settings = scan.report().tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .unwrap();
    assert!(settings.unresolved.is_empty());
    assert_eq!(settings.merged[0].value.as_ref().unwrap().text, "light");
}
