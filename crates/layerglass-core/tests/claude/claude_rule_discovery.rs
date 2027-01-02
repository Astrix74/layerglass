//! Checks ancestor rules, paths, and imports against `InstructionsLoaded` events emitted by Claude
//! Code 2.1.345 in an isolated project.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Kind, KindId, MemoryOff, Source};
use layerglass_core::{Scan, rules, scan};

fn project() -> Fixture {
    let fx = Fixture::new();
    fx.home("repo/app/marker.txt", "app");
    let path = fx.path("repo/app");
    fx.home(".claude.json", &serde_json::json!({"projects": {path.to_str().unwrap(): {"hasTrustDialogAccepted":true,"lastSessionId":"sample"}}}).to_string());
    fx
}

fn instructions(s: &Scan) -> Kind {
    let setup = &s.report().tools[0].setups[0];
    rules::effective_kinds(setup, &setup.projects[0])
        .into_iter()
        .find(|kind| kind.id == KindId::ClaudeMd)
        .unwrap()
}

#[test]
fn personal_and_ancestor_rules_include_hidden_files_and_keep_their_scope() {
    let fx = project();
    fx.home(".claude/rules/main.md", "personal");
    fx.home("repo/.claude/rules/main.md", "ancestor");
    fx.home("repo/.claude/rules/.nested/base.md", "nested");
    fx.home("repo/.claude/rules/.hidden.md", "hidden");
    fx.home("repo/app/.claude/rules/main.md", "own");
    fx.home("repo/.claude/rules/other.txt", "not a rule");
    fx.home("repo/unrelated/.claude/rules/other.md", "unrelated");
    fx.home("repo/app/.git/HEAD", "ref: refs/heads/master");
    let s = scan(&fx.roots);
    let kind = instructions(&s);
    let order = rules::read_order(&kind);
    let actual: Vec<_> = order
        .now
        .iter()
        .map(|slot| {
            let item = kind.items.iter().find(|item| item.id == slot.item).unwrap();
            let Detail::Memory(memory) = &item.detail else {
                panic!("instruction")
            };
            assert!(memory.off.is_none());
            let file = s.report().files.iter().find(|f| f.id == item.file).unwrap();
            (file.path.as_str(), item.source)
        })
        .collect();
    assert_eq!(
        actual,
        [
            ("~/.claude/rules/main.md", Source::User),
            ("~/repo/.claude/rules/.hidden.md", Source::Project),
            ("~/repo/.claude/rules/.nested/base.md", Source::Project),
            ("~/repo/.claude/rules/main.md", Source::Project),
            ("~/repo/app/.claude/rules/main.md", Source::Project)
        ]
    );
    assert_eq!(kind.items.len(), actual.len());
    assert!(order.later.is_empty() && order.idle.is_empty());
}

#[test]
fn new_ancestor_rules_refresh_without_watching_the_whole_parent_and_exclusions_survive() {
    let fx = project();
    fx.home("repo/.claude/CLAUDE.md", "# Parent");
    fx.home(
        ".claude/settings.json",
        r#"{"claudeMdExcludes":["**/blocked.md"]}"#,
    );
    let watches = scan(&fx.roots).watch_paths();
    assert!(layerglass_core::change_matters(
        &watches,
        &fx.path("repo/.claude/rules")
    ));
    assert!(!layerglass_core::change_matters(
        &watches,
        &fx.path("repo/readme.md")
    ));
    fx.home("repo/.claude/rules/blocked.md", "@../../ignored.md");
    fx.home("repo/ignored.md", "ignored");
    let s = scan(&fx.roots);
    assert!(
        s.watch_paths()
            .iter()
            .any(|watch| watch.path == fx.path("repo/.claude/rules") && watch.tree)
    );
    assert!(layerglass_core::change_matters(
        &s.watch_paths(),
        &fx.path("repo/.claude/rules/.deep/more.md")
    ));
    let kind = instructions(&s);
    let order = rules::read_order(&kind);
    assert_eq!(order.idle.len(), 2);
    for item in kind
        .items
        .iter()
        .filter(|item| order.idle.contains(&item.id))
    {
        let Detail::Memory(memory) = &item.detail else {
            panic!("instruction")
        };
        assert_eq!(memory.off, Some(MemoryOff::Excluded));
    }
}

#[test]
fn only_unqualified_double_stars_are_eager_and_their_imports_follow_them() {
    let fx = project();
    for (name, patterns) in [
        ("all", r#"["**"]"#),
        ("twice", r#"["**","**"]"#),
        ("scalar", r#""**""#),
        ("mixed", r#"["**","src/**"]"#),
        ("folder", r#"["**/*"]"#),
        ("one", r#"["*"]"#),
    ] {
        fx.home(
            &format!("repo/app/.claude/rules/{name}.md"),
            &format!("---\npaths: {patterns}\n---\n@../../{name}.txt\n"),
        );
        fx.home(&format!("repo/app/{name}.txt"), "included");
    }
    let s = scan(&fx.roots);
    let kind = instructions(&s);
    let order = rules::read_order(&kind);
    let now: Vec<_> = order
        .now
        .iter()
        .map(|slot| {
            kind.items
                .iter()
                .find(|i| i.id == slot.item)
                .unwrap()
                .name
                .as_str()
        })
        .collect();
    assert_eq!(
        now,
        [
            "all.md",
            "all.txt",
            "scalar.md",
            "scalar.txt",
            "twice.md",
            "twice.txt"
        ]
    );
    assert_eq!(order.later.len(), 6);
    assert!(order.idle.is_empty());
    let Detail::Memory(rule) = &kind
        .items
        .iter()
        .find(|i| i.name == "all.md")
        .unwrap()
        .detail
    else {
        panic!("rule")
    };
    assert_eq!(rule.paths, ["**"]);
}
