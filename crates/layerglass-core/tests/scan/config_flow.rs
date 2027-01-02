//! Checks registered kinds, items, and sources for each tool, then compares results in a shared
//! home folder and after read access is restored.
#[path = "config_flow/examples.rs"]
mod examples;

use crate::fixtures::Fixture;
use examples::SHARED_SKILL;
use layerglass_core::{
    ReadScope, Scan,
    model::{Detail, FileMeta, FileState, Item, Setup, ToolId, ToolStatus},
    rules, scan, tool_name,
};
use std::{fs, path::Path};

fn setup(snapshot: &Scan, id: ToolId) -> &Setup {
    let name = tool_name(id);
    let tool = snapshot
        .report()
        .tools
        .iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| panic!("couldn't find {name}"));
    let [setup] = tool.setups.as_slice() else {
        panic!(
            "expected one setup for {name}, found {} with tool status {:?}",
            tool.setups.len(),
            tool.status
        );
    };
    let expected = id.kind_infos();
    assert!(!expected.is_empty(), "no kinds registered for {name}");
    for info in expected {
        assert!(
            setup.kinds.iter().any(|k| k.id == info.kind),
            "{name} is missing the kind {} ({:?})",
            info.name.zh,
            info.kind
        );
    }
    setup
}

fn source<'a>(snapshot: &'a Scan, id: &str) -> &'a FileMeta {
    snapshot
        .report()
        .files
        .iter()
        .find(|file| file.id == id)
        .unwrap_or_else(|| panic!("source {id} isn't registered"))
}

fn check_item(snapshot: &Scan, id: ToolId, item: &Item, readable: bool) {
    let name = tool_name(id);
    assert!(!item.id.is_empty(), "{name} item {} has no ID", item.name);
    let folder = match &item.detail {
        Detail::Memories(memory) => {
            assert_eq!(item.file, memory.folder.id);
            Some(&memory.folder)
        }
        Detail::Skill(skill) => skill.folder.as_ref(),
        Detail::Plugin(plugin) => plugin.folder.as_ref(),
        Detail::Declaration(row) => row.contents.as_ref(),
        _ => None,
    };
    if let Some(folder) = folder {
        assert!(!folder.path.is_empty());
        assert_eq!(
            snapshot.directory_page(&folder.id, 0).is_ok(),
            readable,
            "{name} directory {}",
            folder.path
        );
    }
    if !matches!(item.detail, Detail::Memories(_)) {
        let file = source(snapshot, &item.file);
        assert!(!file.path.is_empty());
        let result = snapshot.read_file_for_tool(&item.file, Some(id));
        assert_eq!(
            result.is_ok(),
            readable,
            "{name} item {} from {}",
            item.name,
            file.path
        );
        if let Ok(view) = result {
            assert_eq!(view.state, FileState::Text, "{name} file {}", file.path);
            assert!(
                !view.text.is_empty(),
                "{name} file {} has no text",
                file.path
            );
            if let Some(lines) = &item.lines {
                assert!(
                    lines.from > 0
                        && lines.to >= lines.from
                        && lines.to as usize <= view.text.lines().count(),
                    "{name} item {} has an invalid line range in {}",
                    item.name,
                    file.path
                );
            }
        }
    }
}

fn check_sources(snapshot: &Scan, id: ToolId, readable: bool) {
    for kind in &setup(snapshot, id).kinds {
        let info = layerglass_core::kind_info(id, kind.id).unwrap_or_else(|| {
            panic!(
                "{} reported kind {:?} with no registered name",
                tool_name(id),
                kind.id
            )
        });
        let label = &info.name.zh;
        assert!(
            !label.trim().is_empty() && !info.name.en.trim().is_empty(),
            "{} kind {:?} needs both Chinese and English names",
            tool_name(id),
            kind.id
        );
        assert!(
            !kind.items.is_empty(),
            "{} has no sample declarations for {label} ({:?})",
            tool_name(id),
            kind.id
        );
        for item in &kind.items {
            check_item(snapshot, id, item, readable);
        }
    }
}

fn compare(before: &Scan, after: &Scan, id: ToolId) {
    let (first, second) = (setup(before, id), setup(after, id));
    assert_eq!(
        first.kinds.len(),
        second.kinds.len(),
        "the number of kinds changed for {}",
        tool_name(id)
    );
    for (a, b) in first.kinds.iter().zip(&second.kinds) {
        assert_eq!(a, b, "items changed for {} kind {:?}", tool_name(id), a.id);
    }
    assert_eq!(
        first.files,
        second.files,
        "source files changed for {}",
        tool_name(id)
    );
    for file in &first.files {
        assert_eq!(
            source(before, &file.file),
            source(after, &file.file),
            "{}",
            tool_name(id)
        );
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "only moves sample configuration out and back within the fixture to preserve file and home directory identities"
)]
fn move_configurations(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != ".agents" {
            let target = to.join(entry.file_name());
            assert!(
                !target.exists(),
                "sample configuration already exists at {target:?}"
            );
            fs::rename(entry.path(), target).unwrap();
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "only creates empty configuration directories under the temporary home directory"
)]
fn check_empty(ids: &[ToolId]) {
    let f = Fixture::new();
    for &id in ids {
        fs::create_dir_all(f.path(id.descriptor().unwrap().root)).unwrap();
    }
    let empty = scan(&f.roots);
    for &id in ids {
        let kinds = &setup(&empty, id).kinds;
        assert_eq!(
            kinds.iter().map(|k| k.id).collect::<Vec<_>>(),
            id.kind_infos()
                .iter()
                .map(|info| info.kind)
                .collect::<Vec<_>>(),
            "the kinds in the empty setup for {} don't match the registered kinds",
            tool_name(id)
        );
        for kind in kinds {
            assert!(
                kind.items.is_empty(),
                "an empty configuration for {} produced items of kind {:?}",
                tool_name(id),
                kind.id
            );
        }
    }
}

fn check_shared(snapshot: &Scan, ids: &[ToolId]) {
    let report = snapshot.report();
    let (views, relations) = rules::setup_context(report, &[]);
    assert_eq!(views.iter().map(|v| v.tool).collect::<Vec<_>>(), ids);
    for view in &views {
        assert!(
            view.facts
                .skills
                .values()
                .any(|access| *access == layerglass_core::model::SkillAccess::Both),
            "{} has no skill that both the user and the model can invoke",
            tool_name(view.tool)
        );
    }
    let path = format!("~/{SHARED_SKILL}");
    let shared = report.files.iter().find(|file| file.path == path).unwrap();
    let readers = relations
        .sources
        .iter()
        .find(|s| s.real == shared.real)
        .unwrap();
    assert!(readers.applicable);
    let mut keys = Vec::new();
    for entry in &readers.entries {
        assert!(
            entry.selected,
            "{} didn't select the shared skill",
            tool_name(entry.tool)
        );
        assert_eq!(source(snapshot, &entry.file).real, shared.real);
        let tool = report.tools.iter().find(|tool| tool.id == entry.tool);
        let mut kinds = tool.unwrap().setups[0].kinds.iter();
        let kind = kinds.find(|kind| Some(kind.id) == entry.kind);
        let kind = kind.unwrap_or_else(|| panic!("{entry:?}"));
        let item = kind
            .items
            .iter()
            .find(|item| Some(&item.id) == entry.item.as_ref());
        assert_eq!(item.unwrap().file, entry.file);
        keys.push(entry.tool.descriptor().unwrap().key);
    }
    assert_eq!(keys, examples::SHARED_READERS);
}

#[test]
fn registered_kinds_have_the_same_sources_alone_together_and_after_recovery() {
    let ids: Vec<_> = ToolId::supported().collect();
    check_empty(&ids);
    let f = Fixture::new();
    let home = &f.roots.home;
    let staged = tempfile::tempdir_in(home.parent().unwrap()).unwrap();
    examples::shared(&f);
    let mut separate = Vec::new();
    for &id in &ids {
        examples::populate(id, &f);
        let single = scan(&f.roots);
        let found: Vec<_> = single
            .report()
            .tools
            .iter()
            .filter(|t| t.available())
            .map(|t| t.id)
            .collect();
        assert_eq!(
            found,
            [id],
            "scanning {} alone should find only that tool",
            tool_name(id)
        );
        check_sources(&single, id, true);
        separate.push((id, single));
        move_configurations(home, staged.path());
    }

    move_configurations(staged.path(), home);
    let together = scan(&f.roots);
    check_shared(&together, &ids);
    for (id, single) in separate {
        check_sources(&together, id, true);
        compare(&single, &together, id);
    }

    {
        let _unknown = ReadScope::new(None);
        let blocked = scan(&f.roots);
        for &id in &ids {
            let tool = blocked.report().tools.iter().find(|t| t.id == id).unwrap();
            assert_eq!(tool.status, ToolStatus::Unreadable, "{}", tool_name(id));
            assert!(
                tool.setups
                    .iter()
                    .flat_map(|s| &s.kinds)
                    .all(|k| k.items.is_empty())
            );
            check_sources(&together, id, false);
        }
    }

    let restored = scan(&f.roots);
    check_shared(&restored, &ids);
    for id in ids {
        check_sources(&restored, id, true);
        compare(&together, &restored, id);
    }
}
