//! Tests Claude settings merging through a normal scan. Both sources and masking come from the
//! effective settings stored for the project.

use crate::fixtures::Fixture;
use layerglass_core::model::{Item, MergeHow, MergedKey, ProjectSettings, Source};
use layerglass_core::{Scan, scan};

fn project(f: &Fixture) {
    f.home("work/app/README.md", "fixture");
    f.home(
        ".claude.json",
        &serde_json::json!({"projects": {
            f.path("work/app").to_str().expect("path"): {
                "hasTrustDialogAccepted": true, "lastSessionId": "fixture"
            }
        }})
        .to_string(),
    );
}

fn settings(scan: &Scan) -> &ProjectSettings {
    scan.report().tools[0].setups[0].projects[0]
        .settings
        .as_ref()
        .expect("settings")
}

fn key<'a>(scan: &'a Scan, name: &str) -> &'a MergedKey {
    settings(scan)
        .merged
        .iter()
        .find(|key| key.key == name)
        .expect("key")
}

fn item<'a>(scan: &'a Scan, id: &str) -> &'a Item {
    let setup = &scan.report().tools[0].setups[0];
    setup
        .kinds
        .iter()
        .chain(&setup.projects[0].kinds)
        .flat_map(|kind| &kind.items)
        .find(|item| item.id == id)
        .expect("source row")
}

#[test]
fn ordinary_precedence_keeps_the_winning_row_and_every_source_in_order() {
    use Source::{Local, Managed, Project, User};
    for written in [
        vec![User],
        vec![Project, Local],
        vec![User, Project],
        vec![Local, User],
        vec![User, Project, Local, Managed],
    ] {
        let f = Fixture::new();
        project(&f);
        for source in &written {
            let content = format!(r#"{{"model":"{source:?}"}}"#);
            match source {
                Managed => f.system(
                    "Library/Application Support/ClaudeCode/managed-settings.json",
                    &content,
                ),
                Local => f.home("work/app/.claude/settings.local.json", &content),
                Project => f.home("work/app/.claude/settings.json", &content),
                User => f.home(".claude/settings.json", &content),
                _ => unreachable!(),
            };
        }
        let scan = scan(&f.roots);
        let model = key(&scan, "model");
        let order: Vec<_> = [Managed, Local, Project, User]
            .into_iter()
            .filter(|source| written.contains(source))
            .collect();
        assert_eq!(item(&scan, &model.winner).source, order[0]);
        assert_eq!(
            model.value.as_ref().unwrap().text,
            format!("{:?}", order[0])
        );
        assert_eq!(model.how, MergeHow::Wins);
        assert_eq!(
            model
                .all
                .iter()
                .map(|id| item(&scan, id).source)
                .collect::<Vec<_>>(),
            order
        );
        assert_eq!(
            model
                .value
                .as_ref()
                .unwrap()
                .written
                .as_ref()
                .expect("source")
                .file,
            item(&scan, &model.winner).file
        );
    }
}

#[test]
fn later_managed_files_win_and_preserve_both_source_rows() {
    let f = Fixture::new();
    project(&f);
    let first = "Library/Application Support/ClaudeCode/managed-settings.json";
    let later = "Library/Application Support/ClaudeCode/managed-settings.d/50-team.json";
    f.system(first, r#"{"model":"first"}"#);
    f.system(later, r#"{"model":"later"}"#);
    let scan = scan(&f.roots);
    let model = key(&scan, "model");
    assert_eq!(model.value.as_ref().unwrap().text, "later");
    assert_eq!(model.winner, model.all[0]);
    assert_eq!(model.all.len(), 2);
    for (id, path) in model.all.iter().zip([later, first]) {
        let source = item(&scan, id);
        assert_eq!(source.source, Source::Managed);
        assert!(
            scan.report()
                .files
                .iter()
                .find(|file| file.id == source.file)
                .expect("file")
                .path
                .ends_with(path)
        );
    }
}

#[test]
fn lists_deduplicate_plain_values_and_preserve_different_masked_rules_with_their_sources() {
    let f = Fixture::new();
    project(&f);
    let tokens = [
        "personal-list-secret-for-test",
        "project-list-secret-for-test",
    ];
    for (path, token) in [
        ".claude/settings.json",
        "work/app/.claude/settings.local.json",
    ]
    .into_iter()
    .zip(tokens)
    {
        f.home(
            path,
            &serde_json::json!({"permissions": {"allow": [
                format!("Bash(gh api --token '{token}')"), "Read".to_owned()
            ]}})
            .to_string(),
        );
    }
    let scan = scan(&f.roots);
    let allowed = key(&scan, "permissions.allow");
    assert_eq!(allowed.how, MergeHow::Combined);
    assert_eq!(allowed.value.as_ref().unwrap().count, 3);
    assert_eq!(allowed.value.as_ref().unwrap().entries.len(), 3);
    let entries = &allowed.value.as_ref().unwrap().entries;
    assert_eq!(entries[1].text, "Read");
    assert_eq!(entries[0].text, entries[2].text);
    assert!(entries[0].text.contains("••••••••"));
    for (entry, token) in [&entries[0], &entries[2]].into_iter().zip(tokens) {
        let written = entry.written.as_ref().expect("source");
        let view = scan.read_file(&written.file).expect("file");
        assert!(!view.text.contains(token));
        assert_eq!(
            scan.reveal_secret(&written.file, 0, &view.revision)
                .expect("secret"),
            token
        );
    }
    assert_ne!(
        entries[0].written.as_ref().expect("source").file,
        entries[2].written.as_ref().expect("source").file
    );
    assert_eq!(
        entries[1].written.as_ref().expect("source").file,
        entries[0].written.as_ref().expect("source").file
    );
    let serialized = serde_json::to_string(scan.report()).expect("report");
    assert!(tokens.iter().all(|token| !serialized.contains(token)));
}

#[test]
fn objects_merge_each_name_and_keep_the_origin_of_each_leaf() {
    let f = Fixture::new();
    project(&f);
    f.home(".claude/settings.json", r#"{"env":{"A":"user","B":"user"},"enabledPlugins":{"old@m":true,"same@m":true},"statusLine":{"type":"command","command":"user"}}"#);
    f.home("work/app/.claude/settings.json", r#"{"env":{"B":"project","C":"project"},"enabledPlugins":{"same@m":false,"new@m":true},"statusLine":{"command":"project"}}"#);
    let scan = scan(&f.roots);
    for (name, expected) in [
        (
            "env",
            vec![
                ("A", "user", false),
                ("B", "project", true),
                ("C", "project", true),
            ],
        ),
        (
            "enabledPlugins",
            vec![
                ("old@m", "true", false),
                ("same@m", "false", true),
                ("new@m", "true", true),
            ],
        ),
        (
            "statusLine",
            vec![("type", "command", false), ("command", "project", true)],
        ),
    ] {
        let merged = key(&scan, name);
        assert_eq!(merged.how, MergeHow::Combined);
        assert_eq!(merged.value.as_ref().unwrap().entries.len(), expected.len());
        assert!(merged.value.as_ref().unwrap().written.is_none());
        for (name, text, project) in expected {
            let entry = merged
                .value
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .find(|entry| entry.name.as_deref() == Some(name))
                .expect("member");
            assert_eq!(entry.text, text);
            let file = scan
                .report()
                .files
                .iter()
                .find(|file| file.id == entry.written.as_ref().expect("source").file)
                .expect("file");
            assert_eq!(
                file.path,
                if project {
                    "~/work/app/.claude/settings.json"
                } else {
                    "~/.claude/settings.json"
                }
            );
        }
    }
}

#[test]
fn identical_hook_groups_keep_their_complete_structure_and_separate_sources() {
    let f = Fixture::new();
    project(&f);
    let text = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo same"}]}]}}"#;
    f.home(".claude/settings.json", text);
    f.home("work/app/.claude/settings.local.json", text);
    let scan = scan(&f.roots);
    let hooks = key(&scan, "hooks");
    assert_eq!(hooks.how, MergeHow::Combined);
    assert_eq!(hooks.value.as_ref().unwrap().count, 1);
    assert_eq!(hooks.value.as_ref().unwrap().entries[0].count, 2);
    let groups: Vec<_> = hooks
        .value
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .filter(|entry| entry.depth == 1)
        .collect();
    assert_eq!(groups.len(), 2);
    assert_ne!(groups[0].id, groups[1].id);
    assert_ne!(
        groups[0].written.as_ref().expect("source").file,
        groups[1].written.as_ref().expect("source").file
    );
    assert_eq!(
        hooks
            .value
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .filter(|entry| entry.name.as_deref() == Some("command") && entry.text == "echo same")
            .count(),
        2
    );
}

#[test]
fn single_values_keep_their_source_and_keys_keep_their_first_occurrence_order() {
    let f = Fixture::new();
    project(&f);
    f.home(
        ".claude/settings.json",
        r#"{"b":"one","a":"one","permissions":{"allow":["Read"]}}"#,
    );
    f.home("work/app/.claude/settings.json", r#"{"b":"two"}"#);
    let scan = scan(&f.roots);
    assert_eq!(
        settings(&scan)
            .merged
            .iter()
            .map(|key| key.key.as_str())
            .collect::<Vec<_>>(),
        ["b", "a", "permissions.allow"]
    );
    let allowed = key(&scan, "permissions.allow");
    assert_eq!(allowed.how, MergeHow::Wins);
    assert_eq!(allowed.all.len(), 1);
    assert_eq!(allowed.winner, allowed.all[0]);
    assert_eq!(allowed.value.as_ref().unwrap().entries[0].text, "Read");
    assert_eq!(item(&scan, &allowed.winner).source, Source::User);
}
