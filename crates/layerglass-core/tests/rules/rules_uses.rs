//! Checks the targets of item references and the depth of instruction files relative to the source
//! of each import.
#![allow(clippy::disallowed_methods)] // Writes fixtures only in temporary directories.

use crate::fixtures::Fixture;
use layerglass_core::model::{Detail, Memory};
use layerglass_core::model::{Item, KindId, UseHow};
use layerglass_core::rules::used_by;
use layerglass_core::scan;

#[test]
fn an_imported_instruction_file_sits_one_level_below_the_file_that_imports_it() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "# Top\n\n@a.md\n");
    f.home(".claude/a.md", "# A\n\n@b.md\n");
    f.home(".claude/b.md", "# B\n");
    let s = scan(&f.roots);
    let items: Vec<&Item> = s.report().tools[0].setups[0]
        .kinds
        .iter()
        .find(|k| k.id == KindId::ClaudeMd)
        .map(|k| k.items.iter().collect())
        .unwrap_or_default();
    let memory = |name: &str| -> &Memory {
        match &items.iter().find(|i| i.name == name).expect(name).detail {
            Detail::Memory(memory) => memory,
            other => panic!("not an instruction file: {other:?}"),
        }
    };
    assert_eq!(
        (
            memory("CLAUDE.md").depth,
            memory("a.md").depth,
            memory("b.md").depth
        ),
        (0, 1, 2)
    );
    assert_eq!(memory("CLAUDE.md").parent, None);
    let top = items.iter().find(|i| i.name == "CLAUDE.md").expect("top");
    assert!(top.uses().iter().any(|u| u.how == UseHow::Import));
}

#[test]
fn an_imported_file_and_a_script_a_hook_runs_know_who_uses_them() {
    let f = Fixture::new();
    f.home(".claude/CLAUDE.md", "# Top\n\n@a.md\n");
    f.home(".claude/a.md", "# A\n");
    f.home(".claude/hooks/guard.sh", "#!/bin/sh\n");
    f.home(
        ".claude/settings.json",
        r#"{ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "~/.claude/hooks/guard.sh" } ] } ] } }"#,
    );
    let s = scan(&f.roots);
    let report = s.report();
    let id_of = |kind: KindId, name: &str| {
        report.tools[0].setups[0]
            .kinds
            .iter()
            .find(|k| k.id == kind)
            .and_then(|k| k.items.iter().find(|i| i.name == name))
            .unwrap_or_else(|| panic!("no {name}"))
            .id
            .clone()
    };
    let found = used_by(report, &[], None);
    let imported = id_of(KindId::ClaudeMd, "a.md");
    let top = id_of(KindId::ClaudeMd, "CLAUDE.md");
    assert!(
        found
            .iter()
            .any(|u| u.target == imported && u.by == top && u.how == UseHow::Import)
    );
    let script = report
        .files
        .iter()
        .find(|f| f.path == "~/.claude/hooks/guard.sh")
        .expect("script")
        .id
        .clone();
    assert!(
        found
            .iter()
            .any(|u| u.target == script && u.how == UseHow::Run)
    );
    // List each reference only once.
    let mut keys: Vec<_> = found
        .iter()
        .map(|u| (&u.target, &u.by, u.how as u8))
        .collect();
    let all = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), all);
}
