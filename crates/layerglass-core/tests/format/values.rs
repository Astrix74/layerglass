//! Checks deeply nested values, sources across files, structural IDs, and merged subtrees through a
//! full scan.
#![allow(clippy::disallowed_methods)]

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Item, KindId, Language, Shape, Value};
use layerglass_core::rules::report_change;
use layerglass_core::search::{read_query, search};
use layerglass_core::{Scan, scan};

fn item<'a>(scan: &'a Scan, kind: KindId, name: &str) -> &'a Item {
    scan.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|candidate| candidate.id == kind)
        .expect("kind")
        .items
        .iter()
        .find(|candidate| candidate.name == name)
        .expect("item")
}

fn setting<'a>(scan: &'a Scan, name: &str) -> &'a Value {
    let Detail::Setting(setting) = &item(scan, KindId::Settings, name).detail else {
        panic!("setting")
    };
    &setting.value
}

#[test]
fn nested_values_have_every_descendant_direct_counts_and_stable_source_ids() {
    let f = Fixture::new();
    let text = r#"{"custom":{"one":[{"label":"深层查找","inner":[1,true,null]}],"empty":{}}}"#;
    f.home(".claude/settings.json", text);
    let first = scan(&f.roots);
    let value = setting(&first, "custom");
    assert_eq!(value.count, 2);
    let entries: Vec<_> = value
        .entries
        .iter()
        .map(|entry| (entry.depth, entry.name.as_deref(), entry.count))
        .collect();
    assert_eq!(
        entries,
        [
            (0, Some("one"), 1),
            (1, None, 2),
            (2, Some("label"), 0),
            (2, Some("inner"), 3),
            (3, None, 0),
            (3, None, 0),
            (3, None, 0),
            (0, Some("empty"), 0),
        ]
    );
    let file = &item(&first, KindId::Settings, "custom").file;
    assert!(value.entries.iter().all(|entry| {
        entry
            .written
            .as_ref()
            .is_some_and(|source| &source.file == file)
    }));
    let query = read_query("深层查找");
    assert!(
        search(first.report(), &[], &query, &[], None, Language::Zh)
            .iter()
            .flat_map(|group| &group.results)
            .any(|result| result.item.as_deref()
                == Some(item(&first, KindId::Settings, "custom").id.as_str()))
    );

    f.home(".claude/settings.json", &format!("\n\n{text}"));
    let moved = scan(&f.roots);
    assert_eq!(
        value
            .entries
            .iter()
            .map(|entry| &entry.id)
            .collect::<Vec<_>>(),
        setting(&moved, "custom")
            .entries
            .iter()
            .map(|entry| &entry.id)
            .collect::<Vec<_>>()
    );
    assert!(
        report_change(first.report(), moved.report(), &[])
            .flash
            .is_empty()
    );
    assert_eq!(
        setting(&moved, "custom").entries[2]
            .written
            .as_ref()
            .expect("source")
            .lines
            .from,
        3
    );
}

#[test]
fn merged_hooks_keep_complete_groups_and_each_secrets_actual_file() {
    let f = Fixture::new();
    let project = f.path("work/app");
    std::fs::create_dir_all(&project).expect("project");
    f.home(
        ".claude.json",
        &format!(
            r#"{{"projects":{{"{}":{{"hasTrustDialogAccepted":true,"lastSessionId":"s"}}}}}}"#,
            project.display()
        ),
    );
    for (path, token) in [
        (".claude/settings.json", "personal-secret-for-test"),
        (
            "work/app/.claude/settings.local.json",
            "project-secret-for-test",
        ),
    ] {
        f.home(path, &format!(r#"{{"hooks":{{"Stop":[{{"hooks":[{{"type":"http","url":"https://example.invalid","headers":{{"Authorization":"Bearer {token}"}}}}]}}]}}}}"#));
    }
    let scan = scan(&f.roots);
    let setup = &scan.report().tools[0].setups[0];
    let merged = setup.projects[0].settings.as_ref().expect("settings");
    let hooks = merged
        .merged
        .iter()
        .find(|key| key.key == "hooks")
        .expect("hooks")
        .value
        .as_ref()
        .unwrap();
    assert!(hooks.written.is_none());
    assert_eq!(hooks.count, 1);
    assert_eq!(hooks.entries[0].name.as_deref(), Some("Stop"));
    assert_eq!(hooks.entries[0].count, 2);
    assert!(hooks.entries[0].written.is_none());
    assert_eq!(
        hooks
            .entries
            .iter()
            .filter(|entry| entry.depth == 1)
            .count(),
        2
    );
    let secrets: Vec<_> = hooks
        .entries
        .iter()
        .filter(|entry| entry.name.as_deref() == Some("Authorization"))
        .collect();
    assert_eq!(secrets.len(), 2);
    assert_ne!(
        secrets[0].written.as_ref().expect("source").file,
        secrets[1].written.as_ref().expect("source").file
    );
    for secret in secrets {
        let written = secret.written.as_ref().expect("source");
        let meta = scan
            .report()
            .files
            .iter()
            .find(|file| file.id == written.file)
            .expect("file");
        let view = scan.read_file(&written.file).expect("view");
        assert!(!view.text.contains("secret-for-test"));
        let expected = if meta.path.contains("work/app") {
            "Bearer project-secret-for-test"
        } else {
            "Bearer personal-secret-for-test"
        };
        assert_eq!(
            scan.reveal_secret(
                &written.file,
                secret.secret.expect("whole header"),
                &meta.revision
            )
            .expect("reveal"),
            expected
        );
        assert_eq!(view.revision, meta.revision);
    }
}

#[test]
fn yaml_fields_keep_nested_values_and_anchor_sources() {
    let f = Fixture::new();
    f.home(".claude/skills/nested/SKILL.md", "---\nname: nested\nmetadata:\n  original: &shared\n    title: 你好🌏\n    password: example-fixture-password\n  copied: *shared\n  options: [true, 12, null]\n---\nBody\n");
    let scan = scan(&f.roots);
    let item = item(&scan, KindId::Skills, "nested");
    let Detail::Skill(skill) = &item.detail else {
        panic!("skill")
    };
    let value = &skill
        .fields
        .iter()
        .find(|field| field.name == "metadata")
        .expect("metadata")
        .value;
    assert_eq!(value.shape, Shape::Map);
    assert_eq!(value.count, 3);
    let secrets: Vec<_> = value
        .entries
        .iter()
        .filter(|entry| entry.name.as_deref() == Some("password"))
        .collect();
    assert_eq!(secrets.len(), 2);
    assert_ne!(secrets[0].id, secrets[1].id);
    let meta = scan
        .report()
        .files
        .iter()
        .find(|file| file.id == item.file)
        .expect("file");
    for secret in secrets {
        let written = secret.written.as_ref().expect("source");
        assert_eq!(written.lines.from, 6);
        assert_eq!(written.file, item.file);
        assert_eq!(
            scan.reveal_secret(
                &written.file,
                secret.secret.expect("whole value"),
                &meta.revision
            )
            .expect("reveal"),
            "example-fixture-password"
        );
    }
    assert!(
        !serde_json::to_string(scan.report())
            .expect("json")
            .contains("example-fixture-password")
    );
    assert!(
        !scan
            .read_file(&item.file)
            .expect("file")
            .text
            .contains("example-fixture-password")
    );
    let setups = scan
        .report()
        .tools
        .iter()
        .flat_map(|tool| tool.setups.iter().map(|setup| setup.id.clone()))
        .collect::<Vec<_>>();
    assert!(
        scan.search_text_until(
            &setups,
            &["example-fixture-password".to_owned()],
            None,
            || false
        )
        .hits
        .is_empty()
    );
    assert!(
        !scan
            .search_text_until(&setups, &["Body".to_owned()], None, || false)
            .hits
            .is_empty()
    );
}

#[test]
fn a_marketplace_field_reveals_from_its_source_instead_of_the_install_record() {
    let f = Fixture::new();
    let install = f.path(".claude/plugins/cache/m/p/1");
    let market = f.path(".claude/plugins/marketplaces/m");
    f.home(
        ".claude/settings.json",
        r#"{"enabledPlugins":{"p@m":true}}"#,
    );
    f.home(".claude/plugins/installed_plugins.json", &format!(r#"{{"version":2,"plugins":{{"p@m":[{{"scope":"user","installPath":"{}","version":"1"}}]}}}}"#, install.display()));
    f.home(
        ".claude/plugins/known_marketplaces.json",
        &format!(r#"{{"m":{{"installLocation":"{}"}}}}"#, market.display()),
    );
    f.home(".claude/plugins/cache/m/p/1/README.md", "Plugin\n");
    f.home(".claude/plugins/marketplaces/m/.claude-plugin/marketplace.json", r#"{"name":"m","plugins":[{"name":"p","strict":false,"metadata":{"password":"market-fixture-password"}}]}"#);
    let scan = scan(&f.roots);
    let item = item(&scan, KindId::Plugins, "p");
    let Detail::Plugin(plugin) = &item.detail else {
        panic!("plugin")
    };
    let metadata = &plugin
        .fields
        .iter()
        .find(|field| field.name == "metadata")
        .expect("metadata")
        .value;
    let secret = &metadata.entries[0];
    let written = secret.written.as_ref().expect("source");
    assert_ne!(written.file, item.file);
    let meta = scan
        .report()
        .files
        .iter()
        .find(|file| file.id == written.file)
        .expect("file");
    assert!(meta.path.ends_with("marketplace.json"));
    assert_eq!(
        scan.reveal_secret(
            &written.file,
            secret.secret.expect("secret"),
            &meta.revision
        )
        .expect("reveal"),
        "market-fixture-password"
    );
}
