//! Tests when project settings have no effect, including personal-only values, values blocked by
//! managed switches, and commands governed by the global hook switch. Each case checks the
//! effective value and the reason for ignoring the project value in the scan results.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use crate::fixtures::Fixture;
use layerglass_core::model::{ProjectSettings, Scope, SettingExclusion, Shape};
use layerglass_core::scan;

/// Three settings layers and the folder's trust status. An empty string means the file is absent.
struct Case<'a> {
    /// The administrator's `managed-settings.json`.
    managed: &'a str,
    /// The user's personal `settings.json`.
    user: &'a str,
    /// The project's shared `settings.json`.
    project: &'a str,
    /// Whether the project folder is trusted.
    trusted: bool,
}

/// Scans a group of settings and gives `inspect` two queries. One returns the effective value of a
/// key, using the item count for lists. The other returns the original values that have no effect
/// and the reasons why.
fn check(
    case: &Case<'_>,
    inspect: impl FnOnce(&dyn Fn(&str) -> Option<String>, &dyn Fn(&str) -> Vec<SettingExclusion>),
) {
    let fx = Fixture::new();
    let folder = fx.path("work/app");
    let state = serde_json::json!({"projects": {folder.to_str().unwrap(): {
        "lastSessionId": "fixture", "hasTrustDialogAccepted": case.trusted
    }}});
    fx.home(".claude.json", &state.to_string());
    fx.home("work/app/marker.txt", "fixture");
    if !case.managed.is_empty() {
        fx.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            case.managed,
        );
    }
    if !case.user.is_empty() {
        fx.home(".claude/settings.json", case.user);
    }
    fx.home("work/app/.claude/settings.json", case.project);
    let snapshot = scan(&fx.roots);
    let project = &snapshot.report().tools[0].setups[0].projects[0];
    let settings: &ProjectSettings = project.settings.as_ref().unwrap();
    let names: std::collections::HashMap<_, _> = snapshot.report().tools[0].setups[0]
        .kinds
        .iter()
        .chain(&project.kinds)
        .flat_map(|kind| &kind.items)
        .map(|item| (item.id.as_str(), item.name.as_str()))
        .collect();
    let value = |key: &str| {
        settings
            .merged
            .iter()
            .find(|row| row.key == key)
            .map(|row| match row.value.as_ref().unwrap().shape {
                Shape::List => {
                    let top = row
                        .value
                        .as_ref()
                        .unwrap()
                        .entries
                        .iter()
                        .filter(|entry| entry.depth == 0);
                    top.count().to_string()
                }
                _ => row.value.as_ref().unwrap().text.clone(),
            })
    };
    let excluded = |key: &str| {
        settings
            .not_counted
            .iter()
            .filter(|row| names.get(row.item.as_str()) == Some(&key))
            .map(|row| row.reason.clone())
            .collect()
    };
    inspect(&value, &excluded);
}

/// A value allowed only in personal or managed settings.
fn personal_only() -> SettingExclusion {
    SettingExclusion::Scope {
        allowed: vec![Scope::User, Scope::Managed],
    }
}

/// A value blocked by `key`.
fn locked(key: &str) -> SettingExclusion {
    SettingExclusion::LockedBy { key: key.into() }
}

#[test]
fn a_project_cannot_choose_the_two_modes_that_skip_prompts() {
    for (mode, counts) in [
        ("bypassPermissions", false),
        ("auto", false),
        ("plan", true),
    ] {
        let project = format!(r#"{{"permissions":{{"defaultMode":"{mode}"}}}}"#);
        let case = Case {
            managed: "",
            user: r#"{"permissions":{"defaultMode":"acceptEdits"}}"#,
            project: &project,
            trusted: true,
        };
        check(&case, |value, excluded| {
            let key = "permissions.defaultMode";
            let expected = if counts { mode } else { "acceptEdits" };
            assert_eq!(value(key).as_deref(), Some(expected));
            let reasons = if counts {
                vec![]
            } else {
                vec![personal_only()]
            };
            assert_eq!(excluded(key), reasons, "{mode}");
        });
    }
}

#[test]
fn a_project_can_only_turn_these_switches_off() {
    for key in [
        "bashEditDiffEnabled",
        "sandbox.allowNestedUserNamespaces",
        "remoteControlAtStartup",
    ] {
        for (written, counts) in [("false", true), ("true", false)] {
            let nested = |value: &str| {
                key.rsplit('.').fold(value.to_owned(), |inner, name| {
                    format!(r#"{{"{name}":{inner}}}"#)
                })
            };
            let case = Case {
                managed: "",
                user: "",
                project: &nested(written),
                trusted: true,
            };
            check(&case, |value, excluded| {
                assert_eq!(value(key), counts.then(|| written.into()), "{key}");
                assert_eq!(excluded(key).is_empty(), counts, "{key}");
            });
        }
    }
}

#[test]
fn repository_auto_continue_defaults_to_off_but_keeps_the_winning_source() {
    use layerglass_core::model::Source::{Local, Managed, Project, User};
    for (file, source) in [("settings.json", Project), ("settings.local.json", Local)] {
        for written in [true, false] {
            for (user, managed, expected, winner) in [
                (None, None, false, source),
                (Some(true), None, true, User),
                (Some(false), None, false, User),
                (Some(false), Some(true), true, Managed),
                (Some(true), Some(false), false, Managed),
            ] {
                let fx = Fixture::new();
                let content =
                    |v: bool| serde_json::json!({"autoContinueAtUsageLimit":v}).to_string();
                fx.home(".claude.json", &serde_json::json!({"projects":{fx.path("app").to_str().unwrap():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
                fx.home(&format!("app/.claude/{file}"), &content(written));
                if let Some(v) = user {
                    fx.home(".claude/settings.json", &content(v));
                }
                if let Some(v) = managed {
                    fx.system(
                        "Library/Application Support/ClaudeCode/managed-settings.json",
                        &content(v),
                    );
                }
                let scan = scan(&fx.roots);
                let setup = &scan.report().tools[0].setups[0];
                let project = &setup.projects[0];
                let settings = project.settings.as_ref().unwrap();
                let row = settings
                    .merged
                    .iter()
                    .find(|r| r.key == "autoContinueAtUsageLimit")
                    .unwrap();
                let item = setup
                    .kinds
                    .iter()
                    .chain(&project.kinds)
                    .flat_map(|k| &k.items)
                    .find(|i| i.id == row.winner)
                    .unwrap();
                assert_eq!(item.source, winner);
                assert_eq!(row.value.as_ref().unwrap().text, expected.to_string());
                assert_eq!(
                    row.value.as_ref().unwrap().written.as_ref().unwrap().file,
                    item.file
                );
                assert!(settings.not_counted.is_empty());
            }
        }
    }
}

#[test]
fn a_project_cannot_mask_credentials_or_add_marketplaces_before_trust() {
    let case = Case {
        managed: "",
        user: "",
        project: r#"{
            "sandbox":{"credentials":{"preset":"standard","files":[
                {"path":"~/.a","mode":"mask"},{"path":"~/.b","mode":"deny"}]}},
            "extraKnownMarketplaces":{"team":{"source":{"source":"github","repo":"a/b"}}}}"#,
        trusted: false,
    };
    check(&case, |value, excluded| {
        assert!(value("sandbox.credentials.preset").is_none());
        assert_eq!(excluded("sandbox.credentials.preset"), [personal_only()]);
        assert_eq!(value("sandbox.credentials.files").as_deref(), Some("1"));
        assert!(value("extraKnownMarketplaces").is_none());
        assert!(matches!(
            excluded("extraKnownMarketplaces")[..],
            [SettingExclusion::Trust { .. }]
        ));
    });
}

#[test]
fn the_status_line_follows_the_hook_switches() {
    let line = r#""statusLine":{"type":"command","command":"echo hi"}"#;
    let user = format!(r#"{{"disableAllHooks":true,{line}}}"#);
    let case = Case {
        managed: "",
        user: &user,
        project: "{}",
        trusted: true,
    };
    check(&case, |value, excluded| {
        assert!(value("statusLine").is_none());
        assert_eq!(excluded("statusLine"), [locked("disableAllHooks")]);
    });
    let user = format!("{{{line}}}");
    let case = Case {
        managed: r#"{"allowManagedHooksOnly":true}"#,
        user: &user,
        project: "{}",
        trusted: true,
    };
    check(&case, |value, excluded| {
        assert!(value("statusLine").is_none());
        assert_eq!(excluded("statusLine"), [locked("allowManagedHooksOnly")]);
    });
}

#[test]
fn a_required_sandbox_drops_what_the_project_loosens() {
    let case = Case {
        managed: r#"{"sandbox":{"enabled":true,"allowUnsandboxedCommands":false}}"#,
        user: r#"{"sandbox":{"excludedCommands":["docker *"],"failIfUnavailable":true}}"#,
        project: r#"{"sandbox":{"excludedCommands":["git *"],"failIfUnavailable":false,
            "enableWeakerNestedSandbox":true,"autoAllowBashIfSandboxed":false,
            "filesystem":{"denyRead":["~/x"],"allowWrite":["/tmp"]},"network":{"httpProxyPort":8080}}}"#,
        trusted: true,
    };
    check(&case, |value, excluded| {
        let by = [locked("sandbox.allowUnsandboxedCommands")];
        assert_eq!(value("sandbox.excludedCommands").as_deref(), Some("1"));
        assert_eq!(value("sandbox.failIfUnavailable").as_deref(), Some("true"));
        for key in [
            "sandbox.excludedCommands",
            "sandbox.failIfUnavailable",
            "sandbox.enableWeakerNestedSandbox",
            "sandbox.filesystem.allowWrite",
            "sandbox.network.httpProxyPort",
        ] {
            assert_eq!(excluded(key), by, "{key}");
        }
        // Stricter restrictions still take effect.
        assert_eq!(value("sandbox.filesystem.denyRead").as_deref(), Some("1"));
        assert_eq!(
            value("sandbox.autoAllowBashIfSandboxed").as_deref(),
            Some("false")
        );
    });
}

#[test]
fn a_locked_list_names_the_administrator_switch() {
    let case = Case {
        managed: r#"{"allowManagedPermissionRulesOnly":true,"permissions":{"allow":["Read"]}}"#,
        user: r#"{"permissions":{"allow":["Bash(git *)"]}}"#,
        project: "{}",
        trusted: true,
    };
    check(&case, |value, excluded| {
        assert_eq!(value("permissions.allow").as_deref(), Some("1"));
        assert_eq!(
            excluded("permissions.allow"),
            [locked("allowManagedPermissionRulesOnly")]
        );
    });
}

#[test]
fn personal_hook_switch_still_restricts_commands_after_merging() {
    let case = Case {
        managed: "",
        user: r#"{"disableAllHooks":true,"statusLine":{"type":"command","command":"show"},"fileSuggestion":{"type":"command","command":"files"}}"#,
        project: r#"{"disableAllHooks":false}"#,
        trusted: true,
    };
    check(&case, |value, excluded| {
        for name in ["statusLine", "fileSuggestion"] {
            assert!(value(name).is_none());
            assert_eq!(excluded(name), [locked("disableAllHooks")]);
        }
    });
}
