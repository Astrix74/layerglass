//! Scans a temporary configuration twice with a change between scans. Checks which items and files
//! should be highlighted briefly and which sources the notification should list.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{KindId, Report, ReportChange, ShownSetup, ToolId};
use layerglass_core::rules::report_change;
use layerglass_core::scan;

/// Finds an item ID by name and kind in the first setup.
fn item_id(report: &Report, kind: KindId, name: &str) -> String {
    report.tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == kind)
        .and_then(|k| k.items.iter().find(|i| i.name == name))
        .unwrap_or_else(|| panic!("no {name}"))
        .id
        .clone()
}

/// Finds a file ID by its display path in the report.
fn file_id(report: &Report, path: &str) -> String {
    report
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no file {path}"))
        .id
        .clone()
}

fn named(change: &ReportChange) -> Vec<&str> {
    change.named.iter().map(|f| f.path.as_str()).collect()
}

/// Scans the temporary configuration, applies `edit`, then scans again and compares visible changes
/// in the first setup.
fn change_after(f: &Fixture, edit: impl FnOnce()) -> (Report, Report, ReportChange) {
    let before = scan(&f.roots).report().clone();
    edit();
    let after = scan(&f.roots).report().clone();
    let change = report_change(&before, &after, &[]);
    (before, after, change)
}

#[test]
fn a_key_whose_value_changed_flashes_and_its_file_is_named() {
    let f = Fixture::new();
    f.home(
        ".claude/settings.json",
        r#"{ "model": "opus", "effortLevel": "high" }"#,
    );
    let (_, after, change) = change_after(&f, || {
        f.home(
            ".claude/settings.json",
            r#"{ "model": "sonnet", "effortLevel": "high" }"#,
        );
    });
    assert_eq!(named(&change), ["~/.claude/settings.json"]);
    assert!(
        change
            .flash
            .contains(&item_id(&after, KindId::Settings, "model"))
    );
    assert!(
        !change
            .flash
            .contains(&item_id(&after, KindId::Settings, "effortLevel"))
    );
}

#[test]
fn a_new_key_flashes_and_a_removed_one_only_names_its_file() {
    let f = Fixture::new();
    f.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    let (before, after, added) = change_after(&f, || {
        f.home(
            ".claude/settings.json",
            r#"{ "model": "opus", "effortLevel": "high" }"#,
        );
    });
    let effort = item_id(&after, KindId::Settings, "effortLevel");
    assert!(added.flash.contains(&effort));
    let removed = report_change(&after, &before, &[]);
    assert_eq!(named(&removed), ["~/.claude/settings.json"]);
    assert!(!removed.flash.contains(&effort));
}

#[test]
fn a_new_secret_near_the_top_doesnt_flash_the_masked_keys_below_it() {
    let f = Fixture::new();
    let token = "ghp_BELOWabcdefghijklmnopqrstuvwxyz01234";
    f.home(
        ".claude/settings.json",
        &format!(r#"{{ "model": "opus", "env": {{ "GITHUB_TOKEN": "{token}" }} }}"#),
    );
    let (_, after, change) = change_after(&f, || {
        f.home(
            ".claude/settings.json",
            &format!(
                r#"{{ "apiKeyHelper": "ghp_ABOVEabcdefghijklmnopqrstuvwxyz01234", "model": "opus", "env": {{ "GITHUB_TOKEN": "{token}" }} }}"#
            ),
        );
    });
    assert!(
        change
            .flash
            .contains(&item_id(&after, KindId::Settings, "apiKeyHelper"))
    );
    assert!(
        !change
            .flash
            .contains(&item_id(&after, KindId::Settings, "env"))
    );
}

#[test]
fn a_tool_rewriting_its_files_without_changing_a_listed_key_says_nothing() {
    let f = Fixture::new();
    f.home(".claude/settings.json", r#"{ "theme": "dark" }"#);
    f.home(".claude.json", r#"{ "numStartups": 1 }"#);
    let (_, _, change) = change_after(&f, || {
        // Move a configuration key to another line and increment a counter maintained by the tool
        // to distinguish position changes from user-visible changes.
        f.home(
            ".claude/settings.json",
            "{\n\n\n\n\n\n  \"theme\": \"dark\"\n}",
        );
        f.home(".claude.json", r#"{ "numStartups": 2 }"#);
    });
    assert!(change.named.is_empty());
    assert!(change.flash.is_empty());
}

#[test]
fn a_file_that_is_a_whole_item_is_named_and_the_item_flashes() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "# Rules\n");
    let (_, after, change) = change_after(&f, || {
        f.home(".claude/CLAUDE.md", "# Rules\n\nBe brief.\n");
    });
    assert_eq!(named(&change), ["~/.claude/CLAUDE.md"]);
    let mut flash = change.flash.clone();
    flash.sort();
    let mut expected = vec![
        item_id(&after, KindId::ClaudeMd, "CLAUDE.md"),
        file_id(&after, "~/.claude/CLAUDE.md"),
    ];
    expected.sort();
    assert_eq!(flash, expected);
}

#[test]
fn a_codex_instruction_body_change_with_unchanged_heading_and_lines_is_reported() {
    let f = Fixture::new();
    f.home(".codex/AGENTS.md", "# Instructions\nBefore");
    let (_, after, change) = change_after(&f, || {
        f.home(".codex/AGENTS.md", "# Instructions\nLatest");
    });
    let item = &after.tools[1].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::CodexInstructions)
        .unwrap()
        .items[0];
    assert_eq!(named(&change), ["~/.codex/AGENTS.md"]);
    assert!(change.flash.contains(&item.id));
}

#[test]
fn a_script_a_hook_runs_is_named_when_it_changes() {
    let f = Fixture::new();
    f.home(".claude/hooks/a.sh", "#!/bin/sh\necho one\n");
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/.claude/hooks/a.sh" } ] } ] } }"#,
    );
    let (_, _, change) = change_after(&f, || {
        f.home(".claude/hooks/a.sh", "#!/bin/sh\necho two\n");
    });
    assert_eq!(named(&change), ["~/.claude/hooks/a.sh"]);
}

#[test]
fn a_record_the_tool_rewrites_for_itself_says_nothing() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    f.home(".claude/plugins/known_marketplaces.json", "{}");
    let (_, _, change) = change_after(&f, || {
        f.home(
            ".claude/plugins/known_marketplaces.json",
            r#"{ "updated": "now" }"#,
        );
    });
    assert!(change.named.is_empty());
    assert!(change.flash.is_empty());
}

#[test]
fn a_settings_file_that_appears_or_goes_is_named_even_with_no_key() {
    let f = Fixture::new();
    f.home(".claude.json", "{}");
    let (without, with, appeared) = change_after(&f, || {
        f.home(".claude/settings.json", "{}");
    });
    assert_eq!(named(&appeared), ["~/.claude/settings.json"]);
    let went = report_change(&with, &without, &[]);
    assert_eq!(named(&went), ["~/.claude/settings.json"]);
}

#[test]
fn a_file_that_breaks_is_named_even_with_nothing_listed_from_it() {
    let f = Fixture::new();
    f.home(".claude/settings.json", "{}");
    let (_, _, change) = change_after(&f, || {
        f.home(".claude/settings.json", "{");
    });
    assert_eq!(named(&change), ["~/.claude/settings.json"]);
}

#[test]
fn only_the_setup_on_screen_counts() {
    let mut f = Fixture::new();
    f.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    f.home("work-profile/settings.json", r#"{ "model": "opus" }"#);
    f.roots.added.push(f.path("work-profile"));
    let before = scan(&f.roots).report().clone();
    f.home("work-profile/settings.json", r#"{ "model": "sonnet" }"#);
    let after = scan(&f.roots).report().clone();
    let setups = &after.tools[0].setups;
    assert_eq!(setups.len(), 2);
    let shown = |index: usize| {
        vec![ShownSetup {
            tool: ToolId::ClaudeCode,
            setup: setups[index].id.clone(),
        }]
    };
    assert!(report_change(&before, &after, &shown(0)).named.is_empty());
    assert_eq!(report_change(&before, &after, &shown(1)).named.len(), 1);
}
