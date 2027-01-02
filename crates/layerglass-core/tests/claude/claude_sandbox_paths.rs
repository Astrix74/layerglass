use crate::fixtures::Fixture;
use layerglass_core::model::{Scope, SettingExclusion, Source};
use layerglass_core::scan;
use serde_json::{Value, json};

const READ: &str = "sandbox.filesystem.allowRead";
const WRITE: &str = "sandbox.filesystem.allowWrite";
const BLOCK: &str = "permissions.blockReadsOutsideWorkingDirectories";

fn check(
    admin: Value,
    user: Value,
    project: Value,
    key: &str,
    expected: &[&str],
    reason: Option<SettingExclusion>,
) {
    for (file, source) in [
        ("settings.json", Source::Project),
        ("settings.local.json", Source::Local),
    ] {
        let f = Fixture::new();
        f.home(".claude.json",&json!({"projects":{f.path("app").to_str().unwrap():{"hasTrustDialogAccepted":true,"lastSessionId":"fixture"}}}).to_string());
        let write = |v: &Value| {
            v.to_string()
                .replace("$HOME", f.roots.home.to_str().unwrap())
        };
        f.system(
            "Library/Application Support/ClaudeCode/managed-settings.json",
            &write(&admin),
        );
        f.home(".claude/settings.json", &write(&user));
        f.home(&format!("app/.claude/{file}"), &write(&project));
        let scan = scan(&f.roots);
        let p = &scan.report().tools[0].setups[0].projects[0];
        let row = p
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .find(|i| i.source == source && i.name == key)
            .unwrap();
        let settings = p.settings.as_ref().unwrap();
        let merged = settings.merged.iter().find(|m| m.key == key);
        assert_eq!(
            settings
                .not_counted
                .iter()
                .find(|r| r.item == row.id)
                .map(|r| &r.reason),
            reason.as_ref()
        );
        if expected.is_empty() {
            assert!(merged.is_none());
        } else {
            let merged = merged.unwrap();
            assert!(
                merged.value.as_ref().unwrap().entries.iter().any(|v| v
                    .written
                    .as_ref()
                    .unwrap()
                    .file
                    == row.file)
            );
            assert_eq!(
                merged
                    .value
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}

fn locked(key: &str) -> Option<SettingExclusion> {
    Some(SettingExclusion::LockedBy { key: key.into() })
}

#[test]
fn repository_cannot_reopen_hidden_credentials() {
    let hidden = json!({"sandbox":{"filesystem":{"allowRead":["~/.ssh","~/.ssh/id","~/.aws/","~/.config/gcloud/x","~/.azure","~/.okta","~/.vault-token","~/.terraform.d/credentials.tfrc.json","~/.terraformrc","~/.gnupg","~/.claude/.credentials.json","$HOME/.ssh/config","../.aws/x"]}}});
    check(
        json!({}),
        json!({}),
        hidden,
        READ,
        &[],
        Some(SettingExclusion::Scope {
            allowed: vec![Scope::User, Scope::Managed],
        }),
    );
    check(
        json!({}),
        json!({}),
        json!({"sandbox":{"filesystem":{"allowRead":["~/.ssh/config","~/.ssh/known_hosts","~/.ssh/allowed_signers","~/.ssh/key.pub","~/.aws2","/net/share","*.key"]}}}),
        READ,
        &[
            "~/.ssh/known_hosts",
            "~/.ssh/allowed_signers",
            "~/.ssh/key.pub",
            "~/.aws2",
            "/net/share",
            "*.key",
        ],
        None,
    );
}

#[test]
fn credentials_left_readable_do_not_exclude_repository_paths() {
    let project = json!({"sandbox":{"filesystem":{"allowRead":["~/.aws"]}}});
    let preset = |value: &str| json!({"sandbox":{"credentials":{"preset":value}}});
    let excluded = Some(SettingExclusion::Scope {
        allowed: vec![Scope::User, Scope::Managed],
    });
    let open = ["~/.aws"];
    for (admin, user, expected, reason) in [
        (json!({}), preset("none"), &open[..], None),
        (preset("none"), json!({}), &open[..], None),
        (preset("standard"), preset("none"), &[], excluded),
    ] {
        check(admin, user, project.clone(), READ, expected, reason);
    }
}

#[test]
fn required_sandbox_filters_paths_individually() {
    let admin = json!({"sandbox":{"enabled":true,"allowUnsandboxedCommands":false,"filesystem":{"denyRead":["//restricted/**","~/app/build/"],"allowRead":["~/.aws"]}}});
    let user = json!({"sandbox":{"filesystem":{"denyRead":["./secret","~/app/tmp"],"allowRead":["~/.ssh"]}}});
    check(
        admin,
        user,
        json!({"sandbox":{"filesystem":{"allowRead":["/net/share","/network","./build/**","tmp/log","/restricted","~/.claude/secret/a","/x/*/y","a?","x[ab]","/restricted2","out/**"]}}}),
        READ,
        &["~/.ssh", "/restricted2", "out/**", "~/.aws"],
        None,
    );
    check(
        json!({"sandbox":{"enabled":true,"network":{"allowManagedDomainsOnly":true}}}),
        json!({}),
        json!({"sandbox":{"filesystem":{"allowRead":["/network/a","x*"]}}}),
        READ,
        &[],
        locked("sandbox.network.allowManagedDomainsOnly"),
    );
}

#[test]
fn outside_reads_block_applies_to_both_lists_unless_isolation_or_managed_paths_override_it() {
    let block = json!({"permissions":{"blockReadsOutsideWorkingDirectories":true}});
    let paths = json!({"sandbox":{"filesystem":{"allowRead":["read"],"allowWrite":["write"]}}});
    for (key, value) in [(READ, "read"), (WRITE, "write")] {
        for layer in 0..3 {
            let mut layers = [json!({}), json!({}), paths.clone()];
            layers[layer]["permissions"] = block["permissions"].clone();
            let [admin, user, project] = layers;
            check(admin, user, project, key, &[], locked(BLOCK));
        }
        check(
            block.clone(),
            json!({"sandbox":{"filesystem":{"disabled":true}}}),
            paths.clone(),
            key,
            &[value],
            None,
        );
        check(
            json!({"sandbox":{"filesystem":{"allowManagedReadPathsOnly":true}}}),
            block.clone(),
            paths.clone(),
            key,
            if key == READ { &[] } else { &["write"] },
            if key == READ {
                locked("sandbox.filesystem.allowManagedReadPathsOnly")
            } else {
                None
            },
        );
    }
}

#[test]
fn required_sandbox_respects_personal_and_managed_credentials_denials() {
    let admin = json!({"sandbox":{"enabled":true,"allowUnsandboxedCommands":false,"credentials":{"files":[{"mode":"deny","path":"~/restricted"}]}}});
    let user = json!({"sandbox":{"credentials":{"files":[{"mode":"deny","path":"./secret/**"},{"mode":"mask","path":"~/public"}]}}});
    check(
        admin,
        user,
        json!({"sandbox":{"filesystem":{"allowRead":["~/restricted/a","~/.claude/secret","~/public"]}}}),
        READ,
        &["~/public"],
        None,
    );
}
