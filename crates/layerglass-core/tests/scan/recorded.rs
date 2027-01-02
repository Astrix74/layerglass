#![allow(clippy::disallowed_methods)]
#[path = "../sessions/fixture.rs"]
mod fixture;

use crate::fixtures::Fixture;
use layerglass_core::{
    Scan, change_matters,
    model::{Project, ToolId},
    rules::project_rows,
    scan,
};
use serde_json::json;

const KIMI: &str = ".kimi-code/projects.json";
const OLD: &str = ".kimi-code/workspaces.json";
const ZCODE: &str = ".zcode/v2/setting.json";
const AGY: &str = ".gemini/antigravity-cli/settings.json";

fn projects<'a>(s: &'a Scan, name: &str) -> &'a [Project] {
    let id = ToolId::try_from(name.to_owned()).unwrap();
    &s.report()
        .tools
        .iter()
        .find(|tool| tool.id == id)
        .unwrap()
        .setups[0]
        .projects
}

fn entry(f: &Fixture, path: &str) -> serde_json::Value {
    json!({"root":f.path(path),"name":"test","kind":"implicit","created_at":"2024-01-01T00:00:00Z","last_opened_at":"2025-01-01T00:00:00.789Z"})
}

fn records(f: &Fixture, file: &str) -> String {
    match file {
        KIMI => {
            json!({"schema_version":1,"projects":{"a":entry(f,"work")},"deleted_project_ids":[]})
        }
        OLD => json!({"workspaces":{"a":entry(f,"work")},"deleted_workspace_ids":[]}),
        ZCODE => json!({"recentProjects":[f.path("work")]}),
        AGY => json!({"trustedWorkspaces":[f.path("work")]}),
        _ => unreachable!(),
    }
    .to_string()
}

#[test]
fn kimi_uses_existing_roots_and_last_opened_time_without_listing_the_registry() {
    for (file, key, deleted) in [
        (KIMI, "projects", "deleted_project_ids"),
        (OLD, "workspaces", "deleted_workspace_ids"),
    ] {
        let f = Fixture::new();
        f.home("work/file", "");
        f.home("removed/file", "");
        f.link(&f.roots.home, "alias");
        f.home(file,&json!({"schema_version":1,key:{
            "a":entry(&f,"work"),"b":entry(&f,"removed"),"c":entry(&f,"missing"),"d":entry(&f,""),"e":entry(&f,"alias"),"f":entry(&f,".."),"g":{"root":"."}
        },deleted:["b"]}).to_string());
        let s = scan(&f.roots);
        let rows = project_rows(s.report(), &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "~/work");
        assert_eq!(rows[0].last_used, Some(1735689600));
        let list = projects(&s, "kimiCode");
        assert_eq!(list.len(), 1);
        assert!(list[0].used && list[0].trust.is_none());
        assert!(s.report().files.iter().all(|v| !v.path.ends_with(file)));
    }
}

#[test]
fn zcode_unites_recent_and_local_saved_projects_once() {
    let f = Fixture::new();
    for name in ["both", "recent", "saved", "remote", "conversation"] {
        f.home(&format!("{name}/file"), "");
    }
    f.home(ZCODE,&json!({"recentProjects":[f.path("both"),f.path("recent")],"lastWorkspaceSession":[
        {"kind":"local","workspacePath":f.path("both")},
        {"kind":"local","workspacePurpose":"project","workspacePath":f.path("saved")},
        {"kind":"local","workspacePurpose":"conversation","workspacePath":f.path("conversation")},
        {"kind":"remote","workspacePath":f.path("remote"),"localWorkspacePath":f.path("remote")}
    ]}).to_string());
    let s = scan(&f.roots);
    let list = projects(&s, "zCode");
    assert_eq!(list.len(), 3);
    assert!(
        list.iter()
            .all(|p| p.used && p.last_used.is_none() && p.trust.is_none())
    );
    assert_eq!(
        project_rows(s.report(), &[])
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["both", "recent", "saved"]
    );
    assert!(s.report().files.iter().all(|v| !v.path.ends_with(ZCODE)));
}

#[test]
fn project_database_limits_preserve_settings_and_unrelated_tools() {
    use layerglass_core::{
        NoPreferences, SessionCloner, SessionError, scan_with_project_databases,
    };
    use std::{fs::File, path::Path, sync::Arc};

    struct RefuseCopy(bool);
    impl SessionCloner for RefuseCopy {
        fn copy(
            &self,
            _: &File,
            _: Option<&File>,
        ) -> Result<Box<dyn AsRef<Path> + Send>, SessionError> {
            Err(if self.0 {
                SessionError::TooLarge
            } else {
                SessionError::Busy
            })
        }
    }
    let f = Fixture::new();
    f.home("work/file", "");
    f.home(ZCODE, &records(&f, ZCODE));
    f.home(".zcode/v2/tasks-index.sqlite", "");
    f.home(".zcode/cli/db/db.sqlite", "");
    f.home(".local/share/opencode/opencode.db", "");
    let plain = scan(&f.roots);
    assert_eq!(project_rows(plain.report(), &[]).len(), 1);
    assert!(!plain.installations().iter().any(|i| i.restricted));
    assert!(
        plain
            .report()
            .tools
            .iter()
            .find(|t| layerglass_core::tool_name(t.id) == "OpenCode")
            .unwrap()
            .setups
            .is_empty()
    );
    for large in [false, true] {
        let scanned = scan_with_project_databases(
            &f.roots,
            Arc::new(NoPreferences),
            None,
            &Default::default(),
            Some(&RefuseCopy(large)),
            |_| {},
        );
        let rows = project_rows(scanned.report(), &[]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "work");
        assert_eq!(
            scanned
                .installations()
                .iter()
                .filter(|i| i.restricted)
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            ["OpenCode", "ZCode"]
        );
        for path in [
            ".zcode/v2/tasks-index.sqlite",
            ".zcode/cli/db/db.sqlite",
            ".local/share/opencode/opencode.db",
        ] {
            assert!(!change_matters(&scanned.watch_paths(), &f.path(path)));
        }
    }
}

#[test]
fn project_database_links_cannot_supply_a_directory_outside_the_settings_folder() {
    let f = Fixture::new();
    f.link(
        &f.home("unrelated.sqlite", ""),
        ".zcode/v2/tasks-index.sqlite",
    );
    let scanned = layerglass_core::scan_with_project_databases(
        &f.roots,
        std::sync::Arc::new(layerglass_core::NoPreferences),
        None,
        &Default::default(),
        Some(fixture::no_database().as_ref()),
        |_| {},
    );
    assert!(project_rows(scanned.report(), &[]).is_empty());
    assert!(
        scanned
            .installations()
            .iter()
            .any(|i| i.name == "ZCode" && i.restricted)
    );
}

#[test]
fn trusted_antigravity_workspace_does_not_imply_use() {
    let f = Fixture::new();
    f.home("work/file", "");
    f.home(AGY, &records(&f, AGY));
    let s = scan(&f.roots);
    let list = projects(&s, "antigravityCli");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].trust, Some(true));
    assert!(!list[0].used && list[0].last_used.is_none());
    assert_eq!(project_rows(s.report(), &[]).len(), 1);
}

#[test]
fn unreadable_or_linked_records_never_supply_projects_or_fall_back_to_legacy() {
    for file in [KIMI, OLD, ZCODE, AGY] {
        for case in ["", "{", "directory", "link", "dangling"] {
            let f = Fixture::new();
            f.home("work/file", "");
            f.home(".kimi-code/config.toml", "default_model='demo'");
            if file == KIMI {
                f.home(OLD, &records(&f, OLD));
            }
            match case {
                "link" => {
                    f.link(&f.home("other.json", &records(&f, file)), file);
                }
                "dangling" => {
                    f.link(&f.path("missing"), file);
                }
                "directory" => {
                    f.home(&format!("{file}/child"), "");
                }
                _ => {
                    f.home(file, case);
                }
            }
            let s = scan(&f.roots);
            assert!(project_rows(s.report(), &[]).is_empty(), "{file} {case}");
            assert!(
                s.report()
                    .files
                    .iter()
                    .any(|v| v.path.ends_with(".kimi-code/config.toml"))
            );
        }
    }
}

#[test]
fn creating_the_desktop_state_directory_is_watched() {
    let f = Fixture::new();
    f.home(".zcode/cli/config.json", "{}");
    let watches = scan(&f.roots).watch_paths();
    assert!(change_matters(&watches, &f.path(".zcode/v2")));
}

#[test]
fn record_changes_and_the_transition_from_legacy_are_watched() {
    for file in [KIMI, OLD, ZCODE, AGY] {
        let f = Fixture::new();
        f.home("work/file", "");
        f.home(file, &records(&f, file));
        let s = scan(&f.roots);
        assert_eq!(project_rows(s.report(), &[]).len(), 1);
        let changed = f.home(if file == OLD { KIMI } else { file }, "{}");
        assert!(change_matters(&s.watch_paths(), &changed), "{file}");
        assert!(project_rows(scan(&f.roots).report(), &[]).is_empty());
    }
}

fn native_tools(f: &Fixture) {
    f.home(".claude/settings.json", "{}");
    f.home(".codex/config.toml", "model='personal'");
}

#[test]
fn kimi_project_has_both_native_configurations_without_borrowing_trust() {
    use layerglass_core::model::{ConfigIgnored, Detail, SettingTrust};
    let f = Fixture::new();
    native_tools(&f);
    f.home(KIMI, &records(&f, KIMI));
    f.home(
        "work/.claude/settings.json",
        r#"{"permissions":{"allow":["Read"]}}"#,
    );
    f.home("work/.codex/config.toml", "model='project'");
    let s = scan(&f.roots);
    let rows = project_rows(s.report(), &[]);
    assert_eq!(rows[0].tools.len(), 3);
    for name in ["claudeCode", "codex"] {
        let p = &projects(&s, name)[0];
        assert!(!p.used && p.trust.is_none() && p.last_used.is_none() && !p.preview);
        assert!(
            p.kinds
                .iter()
                .flat_map(|k| &k.items)
                .any(|i| match &i.detail {
                    Detail::Setting(setting) =>
                        setting.key == "permissions.allow"
                            && setting.trust == SettingTrust::Required,
                    Detail::ConfigKey(key) =>
                        i.name == "model" && key.ignored == Some(ConfigIgnored::Untrusted),
                    _ => false,
                }),
            "{name}"
        );
    }
}

#[test]
fn shared_files_and_personal_links_do_not_count_but_new_entries_are_watched() {
    for (tool, entry) in [
        ("claudeCode", ".claude"),
        ("claudeCode", "CLAUDE.md"),
        ("claudeCode", "CLAUDE.local.md"),
        ("claudeCode", ".mcp.json"),
        ("codex", ".codex"),
        ("codex", "AGENTS.override.md"),
    ] {
        let f = Fixture::new();
        native_tools(&f);
        f.home(ZCODE, &records(&f, ZCODE));
        f.home("work/AGENTS.md", "shared");
        f.home("work/.agents/skills/demo/SKILL.md", "shared");
        let before = scan(&f.roots);
        assert_eq!(project_rows(before.report(), &[])[0].tools.len(), 1);
        let path = format!("work/{entry}");
        assert!(
            change_matters(&before.watch_paths(), &f.path(&path)),
            "{entry}"
        );
        if matches!(entry, ".claude" | ".codex") {
            f.link(&f.path(entry), &path);
            let linked = scan(&f.roots);
            assert!(projects(&linked, tool).is_empty());
            assert!(change_matters(&linked.watch_paths(), &f.path(&path)));
            std::fs::remove_file(f.path(&path)).unwrap();
            f.home(&format!("{path}/file"), "");
        } else {
            f.home(&path, "{}");
        }
        assert_eq!(projects(&scan(&f.roots), tool).len(), 1, "{entry}");
    }
}

#[test]
fn a_personal_config_inside_the_project_does_not_identify_the_project() {
    let mut f = Fixture::new();
    f.home("work/.claude/settings.json", "{}");
    f.home("work/.codex/config.toml", "");
    f.roots.added = vec![f.path("work/.claude"), f.path("work/.codex")];
    f.home(KIMI, &records(&f, KIMI));
    let s = scan(&f.roots);
    for tool in ["claudeCode", "codex"] {
        assert!(projects(&s, tool).is_empty());
    }
}

#[test]
fn claude_and_codex_check_each_others_records_without_duplicating_their_own() {
    let f = Fixture::new();
    native_tools(&f);
    f.home(
        ".claude.json",
        &json!({"projects":{f.path("one").display().to_string():{"lastSessionId":"demo"}}})
            .to_string(),
    );
    f.home(
        ".codex/config.toml",
        &format!(
            "[projects.'{}']\ntrust_level='trusted'",
            f.path("two").display()
        ),
    );
    for dir in ["one", "two"] {
        f.home(&format!("{dir}/.claude/settings.json"), "{}");
        f.home(&format!("{dir}/.codex/config.toml"), "");
    }
    let s = scan(&f.roots);
    let rows = project_rows(s.report(), &[]);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.tools.len() == 2));
    for name in ["claudeCode", "codex"] {
        assert_eq!(projects(&s, name).len(), 2);
    }
}
