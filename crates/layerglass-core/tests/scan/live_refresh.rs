//! Checks that repeated scans of identical inputs produce identical reports, damaged files don't
//! block other reads, and results recover after repair. Also checks which paths are watched.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{KindId, Report};
use layerglass_core::{NoPreferences, change_matters, scan, scan_with_preview};
use std::sync::Arc;

fn json(report: &Report) -> String {
    serde_json::to_string(report).expect("json")
}

fn settings_items(report: &Report) -> usize {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .map_or(0, |k| k.items.len())
}

#[test]
fn the_same_files_give_the_same_report() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "model": "opus", "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/.claude/hooks/a.sh" } ] } ] } }"#,
    );
    f.home(".claude/hooks/a.sh", "#!/bin/sh\n");
    f.home(".claude/CLAUDE.md", "# Me\n\n@rules/a.md\n");
    f.home(".claude/rules/a.md", "# A\n");
    f.home(".claude/skills/one/SKILL.md", "---\nname: one\n---\n");
    f.home(".claude/skills/two/SKILL.md", "---\nname: two\n---\n");
    f.home(".claude/agents/r.md", "---\nname: r\n---\n");
    assert_eq!(json(scan(&f.roots).report()), json(scan(&f.roots).report()));
}

#[cfg(unix)]
#[test]
fn a_folder_replaced_while_the_app_shows_the_tools_is_read_as_it_is_now() {
    let f = Fixture::new();
    f.home("first/config.toml", "default_model = \"before\"\n");
    f.home("second/config.toml", "default_model = \"after\"\n");
    let link = f.roots.home.join(".kimi-code");
    std::os::unix::fs::symlink("first", &link).unwrap();
    let snapshot = scan_with_preview(&f.roots, Arc::new(NoPreferences), None, |_| {
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("second", &link).unwrap();
    });
    let report = json(snapshot.report());
    assert!(report.contains("after"));
    assert!(!report.contains("before"));
}

#[test]
fn a_file_broken_and_fixed_comes_back() {
    let f = Fixture::new();
    let good = r#"{ "model": "opus", "effortLevel": "high" }"#;
    let path = f.home(".claude/settings.json", good);
    let before = scan(&f.roots);
    assert_eq!(settings_items(before.report()), 2);

    // Keep the file even when a comma is missing. The report should locate the syntax error.
    std::fs::write(
        &path,
        "{ \"model\": \"opus\"\n  \"effortLevel\": \"high\" }\n",
    )
    .expect("write");
    let broken = scan(&f.roots);
    assert_eq!(settings_items(broken.report()), 0);
    let file = broken
        .report()
        .files
        .iter()
        .find(|m| m.name == "settings.json")
        .expect("the file");
    assert_eq!(file.error.as_ref().map(|e| e.line), Some(2));
    assert!(broken.read_file(&file.id).is_ok());

    // Saving valid content again should restore the previous display.
    std::fs::write(&path, good).expect("write");
    assert_eq!(json(scan(&f.roots).report()), json(before.report()));
}

#[test]
fn watches_what_can_change_and_leaves_the_rest_of_the_folder_alone() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    f.home(".claude/skills/one/SKILL.md", "---\nname: one\n---\n");
    f.home(".claude/projects/x/session.jsonl", "{}\n");
    f.home(".claude/plugins/cache/m/p/1/plugin.json", "{}\n");
    f.home(".claude/plugins/installed_plugins.json", "{}\n");
    f.home(".claude.json", "{}\n");
    f.home(".zshrc", "export A=1\n");
    let target = f.home("notes/target.md", "# Target\n");
    f.link(&target, ".claude/CLAUDE.md");
    let managed = f.system("Library/Application Support/ClaudeCode/CLAUDE.md", "# M\n");
    let scan = scan(&f.roots);
    let watched = scan.watch_paths();
    let has = |rel: &str, tree: bool| {
        watched
            .iter()
            .any(|w| w.path == f.path(rel) && w.tree == tree)
    };
    // Check directly watched directories, entire subtrees, files outside the tree, and symbolic
    // link targets separately.
    for (rel, tree) in [
        (".claude", false),
        (".claude/plugins", false),
        (".claude/skills", true),
        (".claude/plugins/cache", true),
        (".claude.json", false),
        (".zshrc", false),
        ("notes/target.md", false),
    ] {
        assert!(has(rel, tree), "{rel} in {watched:#?}");
    }
    assert!(
        watched
            .iter()
            .any(|w| w.tree && managed.starts_with(&w.path)),
        "the administrator's folder in {watched:#?}"
    );
    // Register only confirmed watch locations. Exclude unrelated paths such as session logs and the
    // user's home folder.
    assert!(!has(".claude/agents", true));
    assert!(!has("", false) && !has("", true));
    assert!(
        !watched
            .iter()
            .any(|w| w.tree && f.path(".claude/projects/x").starts_with(&w.path)),
        "{watched:#?}"
    );
    // Avoid registering children already covered by a watched subtree.
    assert!(!has(".claude/skills/one/SKILL.md", false));
}

#[test]
fn only_what_the_scan_cares_about_is_reason_to_read_again() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}\n");
    f.home(".claude/skills/one/SKILL.md", "---\nname: one\n---\n");
    f.home(".claude/history.jsonl", "{}\n");
    f.home(".claude/plugins/plugin-directory-cache-v2.json", "{}\n");
    f.home(".claude/plugins/known_marketplaces.json", "{}\n");
    f.home(".claude/plugins/marketplaces/m/.git/HEAD", "ref\n");
    let scan = scan(&f.roots);
    let watched = scan.watch_paths();
    let matters = |rel: &str| change_matters(&watched, &f.path(rel));
    // Cover new and changed configuration files, new directories, and changes within registered
    // subtrees.
    assert!(matters(".claude/settings.json"));
    assert!(matters(".claude/CLAUDE.md"));
    assert!(matters(".claude/rules"));
    assert!(matters(".claude/skills/one/SKILL.md"));
    assert!(matters(".claude/skills/two/SKILL.md"));
    assert!(matters(".claude/plugins/known_marketplaces.json"));
    assert!(matters(".claude/plugins/known_marketplaces_claudeai.json"));
    // Handle frequently updated runtime records alongside configuration files according to their
    // purpose.
    assert!(!matters(".claude/history.jsonl"));
    assert!(!matters(".claude/stats-cache.json"));
    assert!(!matters(".claude/projects/unrelated/transcript.jsonl"));
    assert!(!matters("unrelated/nested.txt"));
    assert!(!matters(".claude/plugins/plugin-directory-cache-v2.json"));
    assert!(!matters(".claude/plugins/marketplaces/m/.git/HEAD"));
    assert!(!matters(".claude/skills/one/.git/index"));
}

#[test]
fn a_single_instruction_refresh_matches_a_new_scan_and_keeps_original_snapshot_isolated() {
    let f = Fixture::new();
    let path = f.home(".claude/CLAUDE.md", "# Original\n");
    let first = scan(&f.roots);
    let id = &first.report().files[0].id;
    let keys = [first.report().tools[0].setups[0].id.clone()];
    assert_eq!(
        first
            .search_text_until(&keys, &["original".into()], None, || false)
            .hits
            .len(),
        1
    );
    f.home(".claude/CLAUDE.md", "# Revised\nBody\n");
    let next = first
        .refresh_file(&f.roots, &path)
        .expect("same object, no dependencies");
    let full = scan(&f.roots);
    assert_eq!(next.report(), full.report());
    assert_eq!(next.watch_paths(), full.watch_paths());
    assert!(first.read_file(id).is_err());
    assert!(
        first
            .search_text_until(&keys, &["original".into()], None, || false)
            .changed_files
    );
    assert_eq!(
        next.search_text_until(&keys, &["revised".into()], None, || false)
            .hits
            .len(),
        1
    );
    assert!(
        next.search_text_until(&keys, &["original".into()], None, || false)
            .hits
            .is_empty()
    );
    {
        // Even if a remounted volume is unrelated to the current file, don't reuse the read status
        // of other sources.
        let _scope = layerglass_core::ReadScope::new(Some(vec![
            layerglass_core::MountedVolume {
                path: b"/".to_vec(),
                flags: layerglass_core::LOCAL_VOLUME_FLAG,
            },
            layerglass_core::MountedVolume {
                path: b"/separate".to_vec(),
                flags: 0,
            },
        ]));
        assert!(next.refresh_file(&f.roots, &path).is_none());
    }
    let other = Fixture::new();
    assert!(next.refresh_file(&other.roots, &path).is_none());
    assert!(next.refresh_file(&f.roots, &f.path("unknown.md")).is_none());
    f.home(".claude/CLAUDE.md", "@./missing.md\n");
    assert!(next.refresh_file(&f.roots, &path).is_none());
    let imported = scan(&f.roots);
    f.home(".claude/CLAUDE.md", "# Restored\n");
    assert!(imported.refresh_file(&f.roots, &path).is_none());
    let replacement = f.home("replacement", "# New object\n");
    std::fs::rename(replacement, &path).unwrap();
    assert!(next.refresh_file(&f.roots, &path).is_none());
}

#[test]
fn a_shared_or_conditional_instruction_never_uses_the_plain_text_shortcut() {
    let f = Fixture::new();
    let path = f.home(".claude/CLAUDE.md", "# Original\n");
    f.link(&path, ".codex/AGENTS.md");
    let rule = f.home(".claude/rules/only.md", "# Rule\n");
    let before = scan(&f.roots);
    f.home(".claude/CLAUDE.md", "# Changed\n");
    f.home(".claude/rules/only.md", "---\npaths: ['*.rs']\n---\n");
    assert!(before.refresh_file(&f.roots, &path).is_none());
    assert!(before.refresh_file(&f.roots, &rule).is_none());
}

#[test]
fn replacing_an_import_alias_or_its_target_matters_but_neighbors_do_not() {
    let f = Fixture::new();
    let target = f.home("source/rules.md", "# Real\n");
    f.link(&target, "links/entry.md");
    f.home(".claude/CLAUDE.md", "@~/links/entry.md\n");
    let watched = scan(&f.roots).watch_paths();
    assert!(change_matters(&watched, &f.path("links/entry.md")));
    assert!(change_matters(&watched, &target));
    assert!(!change_matters(&watched, &f.path("links/sibling.md")));
    assert!(!change_matters(&watched, &f.path("source/session.jsonl")));
}

#[test]
fn changing_an_import_directory_link_reloads_the_new_document_only() {
    let f = Fixture::new();
    f.home("store/a/AGENTS.md", "# First\n");
    f.home("store/b/AGENTS.md", "# Next\n");
    f.link(&f.path("store/a"), "aliases/current");
    f.home(".claude/CLAUDE.md", "@~/aliases/current/AGENTS.md\n");
    let watched = scan(&f.roots).watch_paths();
    assert!(change_matters(&watched, &f.path("aliases/current")));
    assert!(!change_matters(&watched, &f.path("aliases/session.jsonl")));
    std::fs::remove_file(f.path("aliases/current")).unwrap();
    f.link(&f.path("store/b"), "aliases/current");
    let updated = scan(&f.roots).watch_paths();
    assert!(change_matters(&updated, &f.path("store/b/AGENTS.md")));
    assert!(!change_matters(&updated, &f.path("store/a/AGENTS.md")));
}

#[test]
fn registered_folder_recovers_and_detects_a_second_tool_without_watching_unrelated_files() {
    for (first, second) in [
        ("settings.json", "config.toml"),
        ("config.toml", "settings.json"),
    ] {
        let mut f = Fixture::new();
        let root = f.path("custom");
        f.roots.added.push(root.clone());
        f.home(&format!("custom/{first}"), "");
        let watched = scan(&f.roots).watch_paths();
        assert!(change_matters(&watched, &root.join(second)));
        assert!(!change_matters(&watched, &root.join("history.jsonl")));
        assert!(!change_matters(&watched, &root.join("other.txt")));
        std::fs::rename(&root, f.path("away")).unwrap();
        let absent = scan(&f.roots).watch_paths();
        assert!(change_matters(&absent, &root));
        assert!(!change_matters(&absent, &f.path("unrelated")));
    }
}

#[test]
fn codex_desktop_project_list_changes_trigger_refresh_but_are_not_searchable_files() {
    let f = Fixture::new();
    f.home(".codex/config.toml", "");
    let initial = scan(&f.roots);
    let state = f.home(".codex/.codex-global-state.json", "{}");
    assert!(change_matters(&initial.watch_paths(), &state));
    assert!(
        !scan(&f.roots)
            .report()
            .files
            .iter()
            .any(|file| file.name == ".codex-global-state.json")
    );
}

#[test]
fn a_missing_registration_target_can_return_without_watching_above_home() {
    let mut f = Fixture::new();
    let folder = f.path("store/config");
    let link = f.path("alias");
    f.home("store/config/config.toml", "");
    f.link(&folder, "alias");
    f.roots.added.push(link.clone());
    std::fs::rename(&folder, f.path("store/away")).unwrap();
    let absent = scan(&f.roots).watch_paths();
    assert!(change_matters(&absent, &folder));
    assert!(!change_matters(&absent, &f.path("store/sibling")));
    std::fs::remove_file(&link).unwrap();
    let parent = f.roots.home.parent().unwrap();
    f.link(parent, "alias");
    let redirected = scan(&f.roots).watch_paths();
    assert!(change_matters(&redirected, &link));
    assert!(!redirected.iter().any(|path| path.path == parent));
}

#[test]
fn a_home_alias_cannot_register_the_parent_of_the_real_home_as_a_watch_root() {
    let mut f = Fixture::new();
    let parent = f.path("real");
    std::fs::create_dir_all(parent.join("home")).unwrap();
    let alias = f.link(&parent, "alias");
    f.link(&parent, "real/home/registration");
    f.roots.home = alias.join("home");
    f.roots.added.push(f.roots.home.join("registration"));
    let watched = scan(&f.roots).watch_paths();
    assert!(!watched.iter().any(|entry| entry.path == parent));
    assert!(!change_matters(&watched, &parent.join("auth.json")));
}
