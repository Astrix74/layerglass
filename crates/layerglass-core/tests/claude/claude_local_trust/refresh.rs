// Creating or restoring Git metadata triggers reevaluation of local settings. Other Git activity
// remains filtered out.

use super::*;

#[test]
fn creating_a_repository_recomputes_local_permissions() {
    let fx = Fixture::new();
    fx.home(".claude/settings.json", "{}");
    fx.home(
        "work/child/.claude/settings.local.json",
        r#"{"permissions":{"allow":["Read"]}}"#,
    );
    fx.home(".claude.json", &serde_json::json!({"projects":{
        fx.path("work").display().to_string(): {"hasTrustDialogAccepted":true},
        fx.path("work/child").display().to_string(): {"lastSessionId":"fixture","hasTrustDialogAccepted":false}
    }}).to_string());
    let first = scan(&fx.roots);
    assert_eq!(
        setting(project(first.report()), "permissions.allow").trust,
        SettingTrust::Satisfied
    );
    assert!(layerglass_core::change_matters(
        &first.watch_paths(),
        &fx.path("work/child/.git")
    ));
    fx.home("work/child/.git/config", "");
    fx.bytes(
        "work/child/.git/index",
        &git::index(&[".claude/settings.local.json"], 2, HashKind::Sha1, &[]),
    );
    assert_eq!(
        setting(project(scan(&fx.roots).report()), "permissions.allow").trust,
        SettingTrust::Required
    );
}

#[test]
fn restoring_a_missing_shared_index_is_watched_without_pack_noise() {
    let fx = fixture(r#"{"permissions":{"allow":["Read"]}}"#, false, false);
    let shared = git::index(&["unrelated"], 2, HashKind::Sha1, &[]);
    let checksum = gix_index::hash::ObjectId::from_bytes_or_panic(
        &shared[shared.len() - HashKind::Sha1.len_in_bytes()..],
    );
    let path = format!("repo/.git/sharedindex.{checksum}");
    fx.bytes(
        "repo/.git/index",
        &git::index(&[], 2, HashKind::Sha1, &git::split(checksum, 1, 0, 0)),
    );
    let first = scan(&fx.roots);
    assert_eq!(
        setting(project(first.report()), "permissions.allow").trust,
        SettingTrust::Unknown {
            reason: LocalTrustIssue::Unreadable
        }
    );
    let watch = first.watch_paths();
    assert!(layerglass_core::change_matters(&watch, &fx.path(&path)));
    assert!(!layerglass_core::change_matters(
        &watch,
        &fx.path("repo/.git/objects/pack/noise.pack")
    ));
    fx.bytes(&path, &shared);
    assert_eq!(
        setting(project(scan(&fx.roots).report()), "permissions.allow").trust,
        SettingTrust::Satisfied
    );
}
