//! Trust in local settings, Git index refreshes, and MCP approvals that depend on those settings
//! use the same underlying sources. All metadata is built inside the fixture.

use crate::fixtures::{Fixture, git};
use gix_index::hash::Kind as HashKind;
use layerglass_core::{model::*, rules, scan};

fn fixture(local: &str, tracked: bool, broken: bool) -> Fixture {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", "{}");
    fx.home("repo/.git/config", "");
    fx.home("repo/.claude/settings.local.json", local);
    fx.home("repo/parent/child/.claude/settings.json", "{}");
    fx.home(
        "repo/parent/child/.mcp.json",
        r#"{"mcpServers":{"server":{"command":"example"}}}"#,
    );
    fx.home(".claude.json", &serde_json::json!({"projects":{
        fx.path("repo/parent").display().to_string(): {"hasTrustDialogAccepted":true},
        fx.path("repo/parent/child").display().to_string(): {"lastSessionId":"fixture","hasTrustDialogAccepted":false}
    }}).to_string());
    if broken {
        fx.bytes("repo/.git/index", b"invalid-index");
    } else {
        fx.bytes(
            "repo/.git/index",
            &git::index(
                if tracked {
                    &[".claude/settings.local.json"]
                } else {
                    &[]
                },
                2,
                HashKind::Sha1,
                &[],
            ),
        );
    }
    fx
}

fn project(report: &Report) -> &Project {
    report.tools[0].setups[0]
        .projects
        .iter()
        .find(|project| project.name == "child")
        .unwrap()
}

fn setting<'a>(project: &'a Project, key: &str) -> &'a Setting {
    project
        .kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .find_map(|item| match &item.detail {
            Detail::Setting(setting) if setting.key == key && item.source == Source::Local => {
                Some(setting)
            }
            _ => None,
        })
        .unwrap()
}

fn server(project: &Project) -> &McpServer {
    project
        .kinds
        .iter()
        .flat_map(|kind| &kind.items)
        .find_map(|item| match &item.detail {
            Detail::McpServer(server) if item.name == "server" => Some(server),
            _ => None,
        })
        .unwrap()
}

#[test]
fn tracked_local_authorizations_wait_for_own_trust_while_untracked_ones_apply() {
    for tracked in [false, true] {
        let fx = fixture(
            r#"{"permissions":{"allow":["Read"],"deny":["Bash"]},"enableAllProjectMcpServers":true}"#,
            tracked,
            false,
        );
        let scan = scan(&fx.roots);
        let here = project(scan.report());
        let expected = if tracked {
            SettingTrust::Required
        } else {
            SettingTrust::Satisfied
        };
        assert_eq!(setting(here, "permissions.allow").trust, expected);
        assert_eq!(setting(here, "enableAllProjectMcpServers").trust, expected);
        assert_eq!(
            setting(here, "permissions.deny").trust,
            SettingTrust::Satisfied
        );
        assert_eq!(server(here).off, tracked.then_some(McpOff::NotApproved));
        let settings = here.settings.as_ref().unwrap();
        assert_eq!(
            settings
                .merged
                .iter()
                .any(|key| key.key == "permissions.allow"),
            !tracked
        );
        assert!(
            settings
                .merged
                .iter()
                .any(|key| key.key == "permissions.deny")
        );
    }
}

#[test]
// Removes only the temporary configuration directory this test creates.
#[allow(clippy::disallowed_methods)]
fn a_linked_claude_folder_needs_own_trust_even_when_its_file_is_untracked() {
    let fx = fixture("{}", false, false);
    let target = fx.home(
        "local-files/settings.local.json",
        r#"{"permissions":{"allow":["Read"]}}"#,
    );
    std::fs::remove_dir_all(fx.path("repo/.claude")).unwrap();
    fx.link(target.parent().unwrap(), "repo/.claude");
    let scan = scan(&fx.roots);
    assert_eq!(
        setting(project(scan.report()), "permissions.allow").trust,
        SettingTrust::Required
    );
}

#[test]
fn unreadable_git_results_are_unknown_and_do_not_count_as_effective_or_as_approved() {
    let fx = fixture(
        r#"{"permissions":{"allow":["Read"]},"enableAllProjectMcpServers":true}"#,
        false,
        true,
    );
    let scan = scan(&fx.roots);
    let here = project(scan.report());
    assert_eq!(
        setting(here, "permissions.allow").trust,
        SettingTrust::Unknown {
            reason: LocalTrustIssue::Invalid
        }
    );
    assert_eq!(server(here).off, Some(McpOff::UnknownLocalTrust));
    assert!(
        !here
            .settings
            .as_ref()
            .unwrap()
            .merged
            .iter()
            .any(|key| key.key == "permissions.allow")
    );
    assert!(
        scan.report()
            .files
            .iter()
            .all(|file| !file.path.contains("/.git/"))
    );
    assert!(
        scan.search_text_until(
            &[scan.report().tools[0].setups[0].id.clone()],
            &["invalid-index".into()],
            None,
            || false
        )
        .hits
        .is_empty()
    );
}

#[test]
fn unknown_local_false_can_make_a_lower_approval_uncertain_but_explicit_named_approval_remains() {
    let fx = fixture(r#"{"enableAllProjectMcpServers":false}"#, false, true);
    fx.home(
        ".claude/settings.json",
        r#"{"enableAllProjectMcpServers":true}"#,
    );
    assert_eq!(
        server(project(scan(&fx.roots).report())).off,
        Some(McpOff::UnknownLocalTrust)
    );
    fx.home(
        ".claude/settings.json",
        r#"{"enabledMcpjsonServers":["server"]}"#,
    );
    assert_eq!(server(project(scan(&fx.roots).report())).off, None);
}

#[test]
fn an_index_change_refreshes_the_decision_without_listing_git_noise_as_configuration() {
    let fx = fixture(r#"{"permissions":{"allow":["Read"]}}"#, false, false);
    let first = scan(&fx.roots);
    assert_eq!(
        setting(project(first.report()), "permissions.allow").trust,
        SettingTrust::Satisfied
    );
    let watch = first.watch_paths();
    assert!(layerglass_core::change_matters(
        &watch,
        &fx.path("repo/.git/index")
    ));
    assert!(!layerglass_core::change_matters(
        &watch,
        &fx.path("repo/.git/objects/pack/new.pack")
    ));
    fx.bytes(
        "repo/.git/index",
        &git::index(&[".claude/settings.local.json"], 2, HashKind::Sha1, &[]),
    );
    let second = scan(&fx.roots);
    assert_eq!(
        setting(project(second.report()), "permissions.allow").trust,
        SettingTrust::Required
    );
    assert!(
        !rules::report_change(first.report(), second.report(), &[])
            .flash
            .is_empty()
    );
}

#[test]
fn own_trust_satisfies_the_condition_without_requiring_git_metadata() {
    let fx = fixture(
        r#"{"permissions":{"allow":["Read"]},"enableAllProjectMcpServers":true}"#,
        false,
        true,
    );
    fx.home(
        ".claude.json",
        &serde_json::json!({"projects":{
            fx.path("repo").display().to_string(): {"hasTrustDialogAccepted":true},
            fx.path("repo/parent/child").display().to_string(): {"lastSessionId":"fixture"}
        }})
        .to_string(),
    );
    let scan = scan(&fx.roots);
    let here = project(scan.report());
    assert_eq!(
        setting(here, "permissions.allow").trust,
        SettingTrust::Satisfied
    );
    assert_eq!(server(here).off, None);
}

#[path = "claude_local_trust/approval.rs"]
mod approval;
#[path = "claude_local_trust/conditions.rs"]
mod conditions;
#[path = "claude_local_trust/refresh.rs"]
mod refresh;

#[test]
fn outside_read_block_exempts_only_git_untracked_local_paths() {
    for (tracked, broken) in [(true, false), (false, false), (false, true)] {
        let f = fixture(
            r#"{"sandbox":{"filesystem":{"allowRead":["read"],"allowWrite":["write"]}}}"#,
            tracked,
            broken,
        );
        f.home(
            ".claude/settings.json",
            r#"{"permissions":{"blockReadsOutsideWorkingDirectories":true}}"#,
        );
        let scan = scan(&f.roots);
        let project = project(scan.report());
        let settings = project.settings.as_ref().unwrap();
        for (key, value) in [
            ("sandbox.filesystem.allowRead", "read"),
            ("sandbox.filesystem.allowWrite", "write"),
        ] {
            let row = project
                .kinds
                .iter()
                .flat_map(|k| &k.items)
                .find(|i| i.name == key && i.source == Source::Local)
                .unwrap();
            let reason = settings
                .not_counted
                .iter()
                .find(|r| r.item == row.id)
                .map(|r| &r.reason);
            let merged = settings.merged.iter().find(|m| m.key == key);
            if broken {
                assert!(matches!(
                    reason,
                    Some(SettingExclusion::Trust {
                        state: SettingTrust::Unknown { .. }
                    })
                ));
            } else if tracked {
                assert_eq!(
                    reason,
                    Some(&SettingExclusion::LockedBy {
                        key: "permissions.blockReadsOutsideWorkingDirectories".into()
                    })
                );
            } else {
                assert_eq!(reason, None);
                let merged = merged.unwrap();
                assert_eq!(merged.winner, row.id);
                assert_eq!(merged.value.as_ref().unwrap().entries[0].text, value);
            }
            assert_eq!(merged.is_some(), !tracked && !broken);
        }
    }
}
