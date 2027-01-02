use super::*;
use crate::model::{KindId, Memory};

/// Creates an instruction file item with the given source, group, importing parent, and path
/// conditions.
fn memory(id: &str, source: Source, group: Group, parent: Option<&str>, paths: &[&str]) -> Item {
    Item {
        id: id.to_owned(),
        group,
        source,
        plugin: None,
        name: id.to_owned(),
        file: format!("f-{id}"),
        lines: None,
        detail: Detail::Memory(Memory {
            off: None,
            on_demand: !paths.is_empty() || (source == Source::AutoMemory && id != "MEMORY.md"),
            hint: None,
            parent: parent.map(str::to_owned),
            depth: u32::from(parent.is_some()),
            uses: Vec::new(),
            paths: paths.iter().map(|p| (*p).to_owned()).collect(),
        }),
    }
}

fn kind(items: Vec<Item>) -> Kind {
    Kind {
        id: KindId::ClaudeMd,
        files: Vec::new(),
        items,
        unread: Vec::new(),
    }
}

#[test]
fn files_are_read_from_the_widest_to_the_project_and_imports_follow_unnumbered() {
    let order = read_order(&kind(vec![
        memory("project", Source::Project, Group::ClaudeMd, None, &[]),
        memory("MEMORY.md", Source::AutoMemory, Group::ClaudeMd, None, &[]),
        memory("user-rule", Source::User, Group::Rules, None, &[]),
        memory(
            "imported",
            Source::Project,
            Group::ClaudeMd,
            Some("project"),
            &[],
        ),
        memory("user", Source::User, Group::ClaudeMd, None, &[]),
        memory("managed", Source::Managed, Group::ClaudeMd, None, &[]),
        memory("project-rule", Source::Project, Group::Rules, None, &[]),
    ]));
    let now: Vec<(&str, Option<u32>)> = order
        .now
        .iter()
        .map(|s| (s.item.as_str(), s.number))
        .collect();
    assert_eq!(
        now,
        [
            ("managed", Some(1)),
            ("user", Some(2)),
            ("user-rule", Some(3)),
            ("project", Some(4)),
            ("imported", None),
            ("project-rule", Some(5)),
            ("MEMORY.md", Some(6)),
        ]
    );
    assert!(order.later.is_empty());
}

#[test]
fn rules_with_paths_and_memory_files_other_than_the_index_are_read_when_needed() {
    let order = read_order(&kind(vec![
        memory("scoped", Source::Project, Group::Rules, None, &["src/**"]),
        memory("MEMORY.md", Source::AutoMemory, Group::ClaudeMd, None, &[]),
        memory("notes.md", Source::AutoMemory, Group::ClaudeMd, None, &[]),
    ]));
    let now: Vec<&str> = order.now.iter().map(|s| s.item.as_str()).collect();
    assert_eq!(now, ["MEMORY.md"]);
    assert_eq!(order.later, ["scoped", "notes.md"]);
}

#[test]
fn an_import_that_comes_back_around_is_listed_once() {
    let order = read_order(&kind(vec![
        memory("a", Source::User, Group::ClaudeMd, None, &[]),
        memory("b", Source::User, Group::ClaudeMd, Some("a"), &[]),
        memory("c", Source::User, Group::ClaudeMd, Some("b"), &[]),
        // `a` imports `b`, and `b` imports `a` to close the cycle.
        memory("a", Source::User, Group::ClaudeMd, Some("b"), &[]),
    ]));
    let now: Vec<&str> = order.now.iter().map(|s| s.item.as_str()).collect();
    assert_eq!(now, ["a", "b", "c"]);
}
