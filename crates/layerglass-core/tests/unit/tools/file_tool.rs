#![allow(clippy::disallowed_methods)]
use super::*;
use crate::{
    LOCAL_VOLUME_FLAG, MountedVolume, NoPreferences, ReadScope, Roots,
    format::json::Step,
    model::{
        ConfigDomain, FieldOwner,
        declaration::{Content, Reason},
    },
    sources::Fact,
    tools::{kimi::KimiCode, openclaw::OpenClaw, opencode::OpenCode},
};
use std::sync::Arc;

fn files(
    rules: &dyn FileRules,
    rows: &[(&str, &str)],
) -> (tempfile::TempDir, ReadScope, Roots, Inventory) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        user_name: None,
        system: base.join("system"),
        added: Vec::new(),
    };
    let scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let home = roots.home.join(rules.info().root);
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&roots.system).unwrap();
    for (path, text) in rows {
        std::fs::write(home.join(path), text).unwrap();
    }
    let mut b = Builder::new(&roots, Arc::new(NoPreferences));
    let sources = inventory(rules, &mut b, None, &home, None, None).unwrap();
    drop(b);
    (dir, scope, roots, sources)
}

#[test]
fn a_setting_keeps_its_documented_path_separate_from_the_written_path() {
    for (rules, inputs, name, documented, written) in [
        (
            &KimiCode as &dyn FileRules,
            vec![("config.toml", "defaultModel='main'")],
            "default_model",
            vec!["default_model"],
            "defaultModel",
        ),
        (
            &OpenClaw,
            vec![
                ("openclaw.json", "{gateway:{$include:'part.json5'}}"),
                ("part.json5", "{port:8765}"),
            ],
            "gateway.port",
            vec!["gateway", "port"],
            "port",
        ),
    ] {
        let (_dir, _scope, _roots, sources) = files(rules, &inputs);
        let fact = sources
            .files
            .iter()
            .flat_map(|f| &f.facts)
            .find(|f| f.key == name)
            .unwrap();
        assert_eq!(fact.documented.as_ref().unwrap(), &documented);
        assert_eq!(fact.at, At::Path(vec![Step::Name(written.to_owned())]));
    }
}

#[test]
fn terminal_keys_use_the_terminal_table_and_missing_paths_have_no_value() {
    let (_dir, _scope, roots, mut sources) = files(
        &OpenCode,
        &[(
            "cli.json",
            r#"{"theme":{"name":"light"},"animations":true,"unlisted":42}"#,
        )],
    );
    let file = sources
        .files
        .iter_mut()
        .find(|f| f.path.ends_with("/cli.json"))
        .unwrap();
    assert_eq!(file.kind, Category::TerminalSettings);
    for key in ["theme", "animations", "unlisted", "absent"] {
        file.facts.push(Fact::new(
            file.kind,
            key,
            State::Declared,
            Reason::DeclaredHere,
            At::Path(vec![Step::Name(key.to_owned())]),
        ));
    }
    let rows = project_files(
        &mut Builder::new(&roots, Arc::new(NoPreferences)),
        sources,
        &OpenCode,
        "example",
        &roots.home,
        None,
    );
    let items = &rows
        .kinds
        .iter()
        .find(|k| k.id == KindId::Settings)
        .unwrap()
        .items;
    for (name, key, below, topic) in [
        ("theme", None, true, Some("cli-appearance")),
        (
            "animations",
            Some("animations"),
            false,
            Some("cli-appearance"),
        ),
        ("unlisted", None, false, None),
        ("absent", None, false, None),
    ] {
        let Detail::Declaration(row) = &items.iter().find(|i| i.name == name).unwrap().detail
        else {
            panic!()
        };
        if name == "absent" {
            assert!(row.content.is_none() && row.fields.is_empty());
            continue;
        }
        let Some(Content::Setting(setting)) = &row.content else {
            panic!()
        };
        assert_eq!(setting.domain, ConfigDomain::Terminal);
        assert_eq!(setting.doc_key.as_deref(), key);
        assert_eq!(setting.documented_below, below);
        assert_eq!(setting.topic.as_deref(), topic);
    }
}

#[test]
fn a_hook_inherits_only_the_fields_of_its_own_group() {
    let (_dir, _scope, roots, mut sources) = files(
        &OpenCode,
        &[(
            "opencode.json",
            r#"{"hooks":{"events":{"PreToolUse":[{"matcher":"Bash","hooks":[{"command":"first"},{"command":"second"}]}]}},"nested":{"matcher":"ignored","hooks":[{"command":"third"}]}}"#,
        )],
    );
    let file = sources
        .files
        .iter_mut()
        .find(|f| f.path.ends_with("/opencode.json"))
        .unwrap();
    use Step::{Name, Place};
    let path = vec![
        Name("hooks".into()),
        Name("events".into()),
        Name("PreToolUse".into()),
        Place(0),
        Name("hooks".into()),
        Place(1),
    ];
    file.facts.push(Fact::new(
        Category::Hooks,
        "action",
        State::Declared,
        Reason::DeclaredHere,
        At::Path(path),
    ));
    file.facts.push(Fact::new(
        Category::Hooks,
        "ungrouped",
        State::Declared,
        Reason::DeclaredHere,
        At::Path(vec![Name("nested".into()), Name("hooks".into()), Place(0)]),
    ));
    let rows = project_files(
        &mut Builder::new(&roots, Arc::new(NoPreferences)),
        sources,
        &OpenCode,
        "example",
        &roots.home,
        None,
    );
    let find = |name: &str| {
        let Detail::Declaration(row) = &rows
            .kinds
            .iter()
            .flat_map(|k| &k.items)
            .find(|i| i.name == name)
            .unwrap()
            .detail
        else {
            panic!()
        };
        row
    };
    let plain = find("ungrouped");
    let Some(Content::Hook(action)) = &plain.content else {
        panic!()
    };
    assert_eq!(action.matcher, None);
    assert_eq!(action.runs, "third");
    assert!(plain.fields.is_empty());
    let hook = find("action");
    assert_eq!(hook.owner, Some(FieldOwner::Hook));
    let Some(Content::Hook(action)) = &hook.content else {
        panic!()
    };
    assert_eq!(action.matcher.as_deref(), Some("Bash"));
    assert_eq!(action.runs, "second");
    assert!(hook.fields.is_empty());
}

#[test]
fn registering_a_resource_root_does_not_spend_preview_bytes() {
    let (_dir, _scope, roots, _) = files(&KimiCode, &[]);
    let home = roots.home.join(KimiCode.info().root);
    let skill = home.join("skills/example");
    std::fs::create_dir_all(&skill).unwrap();
    let body = "---\nname: example\ndescription: demo\n---\n";
    std::fs::write(skill.join("SKILL.md"), body).unwrap();
    std::fs::write(skill.join("large.txt"), vec![b'a'; 8192]).unwrap();
    let mut b = Builder::new(&roots, Arc::new(NoPreferences));
    let catalog = inventory(&KimiCode, &mut b, None, &home, None, None).unwrap();
    let before = b.preview_bytes_left;
    let rows = project_files(&mut b, catalog, &KimiCode, "demo", &home, None);
    assert!(
        rows.kinds
            .iter()
            .flat_map(|k| &k.items)
            .any(|i| matches!(&i.detail, Detail::Declaration(d) if d.contents.is_some()))
    );
    assert_eq!(before - b.preview_bytes_left, body.len() as u64);
}
