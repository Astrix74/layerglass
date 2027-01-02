//! The shared core must also reject file and search requests once access granted through the system
//! picker is lost.

use crate::fixtures::Fixture;
use layerglass_core::{NoPreferences, PreviewDirectory, scan_with_preview};
use std::sync::Arc;

#[test]
fn presenting_a_preview_requires_the_exact_grant_even_for_the_same_directory() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home("work/project/CLAUDE.md", "temporary");
    let open = || PreviewDirectory::open(&f.path("work/project"), &f.roots).unwrap();
    let first = open();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&first), |_| {});
    let second = open();
    assert_eq!(first.id(), second.id());
    assert!(snapshot.can_present_preview(&first));
    assert!(!snapshot.can_present_preview(&second));
    assert!(!layerglass_core::scan(&f.roots).can_present_preview(&first));
    drop(first);
    assert!(!snapshot.can_present_preview(&second));
}

#[test]
fn a_retained_scan_cannot_continue_reading_after_its_preview_handle_is_dropped() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home("work/project/CLAUDE.md", "previewneedle");
    let dir = PreviewDirectory::open(&f.path("work/project"), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&dir), |_| {});
    let report = snapshot.report();
    let setups = [report.tools[0].setups[0].id.clone()];
    let file = &report
        .files
        .iter()
        .find(|file| file.name == "CLAUDE.md")
        .unwrap()
        .id;
    assert!(snapshot.read_file(file).is_ok());
    assert_eq!(
        snapshot
            .search_text_until(&setups, &["previewneedle".into()], None, || false)
            .hits
            .len(),
        1
    );
    #[cfg(target_os = "macos")]
    assert!(
        snapshot
            .configuration_events()
            .identities()
            .next()
            .is_some()
    );
    assert!(!snapshot.watch_paths().is_empty());
    drop(dir);
    assert!(snapshot.watch_paths().is_empty());
    #[cfg(target_os = "macos")]
    assert!(
        snapshot
            .configuration_events()
            .identities()
            .next()
            .is_none()
    );
    assert!(snapshot.read_file(file).is_err());
    assert!(snapshot.file_preview(file).is_err());
    assert!(
        snapshot
            .search_text_until(&setups, &["previewneedle".into()], None, || false)
            .hits
            .is_empty()
    );
}

#[test]
fn intermediate_aliases_are_watched_by_exact_name_including_links_inside_targets() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home("real/repo/CLAUDE.md", "previewneedle");
    let middle = f.link(&f.path("real"), "other/source");
    let current = f.link(&middle, "links/current");
    let dir = PreviewDirectory::open(&current.join("repo"), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&dir), |_| {});
    let paths = snapshot.watch_paths();
    assert!(layerglass_core::change_matters(&paths, &current));
    assert!(layerglass_core::change_matters(&paths, &middle));
    assert!(!layerglass_core::change_matters(
        &paths,
        &f.path("links/sibling")
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn direct_event_budget_prioritizes_both_tools_and_excludes_unrelated_sources() {
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new();
    let claude = f.home(".claude/settings.json", "{}");
    let codex = f.home(".codex/config.toml", "");
    f.home(
        ".claude/skills/example/SKILL.md",
        "---\nname: example\n---\n",
    );
    f.home(".codex/auth.json", "{}");
    let before = layerglass_core::scan(&f.roots);
    let primary = before
        .configuration_events()
        .identities()
        .collect::<Vec<_>>();
    assert_eq!(primary.len(), 2);
    for path in [claude, codex] {
        let meta = path.metadata().unwrap();
        assert!(primary.contains(&(meta.dev(), meta.ino())));
    }
    for i in 0..50 {
        f.system(
            &format!("Library/Application Support/ClaudeCode/managed-settings.d/{i}.json"),
            "{}",
        );
    }
    let after = layerglass_core::scan(&f.roots);
    let limited = after
        .configuration_events()
        .identities()
        .collect::<Vec<_>>();
    assert_eq!(limited.len(), 32);
    assert!(primary.iter().all(|id| limited.contains(id)));
    assert!(after.configuration_events().identities().eq(limited));
}

#[cfg(target_os = "macos")]
#[test]
fn a_prepared_subscription_never_borrows_a_temporary_project_source() {
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new();
    let user = f.home(".claude/settings.json", "{}").metadata().unwrap();
    f.home("repo/.claude/settings.json", "{}");
    f.home("repo/.claude/settings.local.json", "{}");
    f.home("repo/.codex/config.toml", "");
    f.home("repo/AGENTS.md", "instructions");
    let dir = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&dir), |_| {});
    assert!(
        snapshot
            .report()
            .files
            .iter()
            .any(|file| file.name == "settings.local.json")
    );
    let events = snapshot.configuration_events();
    drop(dir);
    assert!(events.identities().eq([(user.dev(), user.ino())]));
    let (cancel, stop) = std::io::pipe().unwrap();
    let mut stream = events.subscribe(cancel).unwrap();
    drop(stop);
    assert_eq!(stream.next(), None);
}

#[cfg(target_os = "macos")]
#[test]
fn a_link_retargeted_after_selection_invalidates_the_original_entry() {
    let f = Fixture::new();
    let initial = f.home("settings-a.json", "{}");
    let other = f.home("settings-b.json", "{}");
    let path = f.link(&initial, ".claude/settings.json");
    let snapshot = layerglass_core::scan(&f.roots);
    let events = snapshot.configuration_events();
    assert_eq!(events.identities().count(), 1);
    let next = f.link(&other, ".claude/next");
    #[expect(
        clippy::disallowed_methods,
        reason = "only swaps symbolic links in the temporary directory owned by Fixture"
    )]
    std::fs::rename(next, path).unwrap();
    assert!(events.changed());
    let (cancel, _stop) = std::io::pipe().unwrap();
    assert!(events.subscribe(cancel).is_err());
    assert!(
        snapshot
            .configuration_events()
            .identities()
            .next()
            .is_none()
    );
}

#[test]
fn a_project_script_link_cannot_grant_its_destination() {
    let f = Fixture::new();
    f.home(
        "repo/opencode.json",
        r#"{"mcp":{"bin":{"type":"local","command":["node","./test.js"]}}}"#,
    );
    let external = f.home("elsewhere/fixture.txt", "outsidemarker");
    f.link(&external, "repo/test.js");
    let grant = PreviewDirectory::open(&f.path("repo"), &f.roots).unwrap();
    let s = scan_with_preview(&f.roots, Arc::new(NoPreferences), Some(&grant), |_| {});
    assert!(!s.report().files.iter().any(|m| m.path == "~/repo/test.js"));
    let usage = s
        .report()
        .tools
        .iter()
        .flat_map(|t| &t.setups)
        .flat_map(|s| &s.projects)
        .flat_map(|p| &p.kinds)
        .flat_map(|k| &k.items)
        .find_map(|i| match &i.detail {
            layerglass_core::model::Detail::Declaration(d) => {
                d.uses.iter().find(|u| u.text.ends_with("test.js"))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(
        usage.problem,
        Some(layerglass_core::model::ReferenceProblem::OutsideScope)
    );
    assert!(usage.file.is_none());
}

#[test]
fn a_case_alias_of_home_and_its_parent_cannot_be_a_preview() {
    let f = Fixture::new();
    let other = f.roots.home.with_file_name("HOME");
    let link = f.link(&other, "pick");
    if other.canonicalize().ok().as_ref() == Some(&f.roots.home) {
        assert!(PreviewDirectory::open(&link, &f.roots).is_none());
    }
    assert!(PreviewDirectory::open(f.roots.home.parent().unwrap(), &f.roots).is_none());
}
