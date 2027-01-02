//! If a skill directory is replaced during a read, the body, preview, and registered source must
//! remain consistent.
#![allow(clippy::disallowed_methods)] // Tests write only in temporary directories.

use std::fs;
use std::sync::Arc;

use super::{Builder, folder_tree};
use crate::NoPreferences;
use crate::fs::paths;
use crate::machine::Machine;
use crate::model::FileState;

#[test]
fn a_changed_skill_root_cannot_supply_a_new_file_to_the_old_preview() {
    use std::os::unix::fs::symlink;

    let m = Machine::new();
    let old = m.roots.home.join("old");
    let new = m.roots.home.join("new");
    let alias = m.roots.home.join("alias");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&new).unwrap();
    let original = m.file("original.md", b"first");
    symlink(&original, old.join("SKILL.md")).unwrap();
    m.file("new/SKILL.md", b"replacement");
    symlink(&old, &alias).unwrap();
    let file = alias.join("SKILL.md");
    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    let opened = builder.directory.open_root(&alias, None).unwrap();
    assert!(builder.directory.current_root(&opened.id));

    fs::remove_file(&alias).unwrap();
    symlink(&new, &alias).unwrap();
    assert!(!builder.directory.current_root(&opened.id));
    assert!(
        builder
            .skill_file(&file, &original, Some(&opened))
            .is_none()
    );
    assert!(builder.entries.is_empty());
    let next = builder.directory.open_root(&alias, None).unwrap();
    let expected = new.join("SKILL.md");
    let id = builder.skill_file(&file, &expected, Some(&next)).unwrap();
    assert_eq!(builder.text(&id), Some("replacement"));
    assert!(builder.skill_file(&file, &original, Some(&next)).is_none());
}

#[test]
fn a_skill_entry_retargeted_after_discovery_requests_a_fresh_scan() {
    use std::os::unix::fs::symlink;

    let m = Machine::new();
    let a = m.file("a.md", b"a");
    let b = m.file("b.md", b"b");
    let root = m.roots.home.join("skill");
    fs::create_dir(&root).unwrap();
    let file = root.join("SKILL.md");
    symlink(&a, &file).unwrap();
    let _cache = crate::fs::disk::Remembering::start();
    let expected = crate::fs::paths::real_file(&file).unwrap();
    fs::remove_file(&file).unwrap();
    symlink(&b, &file).unwrap();
    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    assert!(folder_tree::skill(&m.roots, &file, &expected, &mut builder).is_none());
    assert!(builder.skill_changed);
    drop(_cache);

    let mut next = Builder::new(&m.roots, Arc::new(NoPreferences));
    let (id, tree) = folder_tree::skill(&m.roots, &file, &b, &mut next).unwrap();
    assert_eq!(next.text(&id), Some("b"));
    assert!(tree.is_some());
    assert!(!next.skill_changed);
}

#[test]
fn a_second_project_cannot_combine_a_cached_skill_with_a_retargeted_root() {
    use std::os::unix::fs::symlink;

    let m = Machine::new();
    let a = m.roots.home.join("a");
    let b = m.roots.home.join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    m.file("a/SKILL.md", b"old");
    m.file("b/SKILL.md", b"new");
    let link = m.roots.home.join("alias");
    symlink(&a, &link).unwrap();
    let _scan = crate::fs::disk::Remembering::start();
    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    let file = link.join("SKILL.md");
    let expected = crate::fs::paths::real_file(&file).unwrap();
    let (id, _) = folder_tree::skill(&m.roots, &file, &expected, &mut builder).unwrap();
    assert_eq!(builder.text(&id), Some("old"));
    fs::remove_file(&link).unwrap();
    symlink(&b, &link).unwrap();
    let cached = crate::fs::paths::real_file(&file).unwrap();
    assert_eq!(cached, expected);
    assert!(folder_tree::skill(&m.roots, &file, &cached, &mut builder).is_none());
    assert!(builder.skill_changed);
    assert_eq!(builder.text(&id), Some("old"));
    assert!(builder.directory.open_root(&link, None).unwrap().added);
}

#[test]
fn a_replaced_skill_with_the_same_path_rolls_back_only_its_new_sources() {
    let m = Machine::new();
    let dir = m.roots.home.join("skill");
    fs::create_dir(&dir).unwrap();
    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    builder.config_dir = m.roots.home.clone();
    let keep = builder.file(&m.file("keep.md", b"kept"));
    let previous = builder.directory.open_root(&dir, None).unwrap();
    fs::rename(&dir, m.roots.home.join("old")).unwrap();
    fs::create_dir(&dir).unwrap();
    let file = m.file("skill/SKILL.md", b"changed");
    m.file("skill/extra.txt", b"extra");

    assert!(folder_tree::skill(&m.roots, &file, &file, &mut builder).is_none());
    assert!(builder.skill_changed);
    assert_eq!(builder.text(&keep), Some("kept"));
    assert_eq!(builder.loaded.len(), 1);
    assert_eq!(builder.entries.len(), 2);
    assert_eq!(builder.metas.len(), 2);
    assert_eq!(builder.touched.len(), 2);
    assert_eq!(builder.metas[1].state, FileState::UncheckedDirectory);
    assert!(!builder.directory.current_root(&previous.id));
    assert!(!builder.directory.open_root(&dir, None).unwrap().added);
}

#[test]
fn a_cached_member_retargeted_outside_never_enters_the_skill_preview_or_search_sources() {
    use std::os::unix::fs::symlink;

    let m = Machine::new();
    let nested = m.roots.home.join("skill/docs/nested");
    let outside = m.roots.home.join("outside");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir(&outside).unwrap();
    let file = m.file("skill/SKILL.md", b"demo");
    let inside = m.file("skill/inside.md", b"visible");
    let external = m.file("outside/external.md", b"outside");
    let alias = m.roots.home.join("skill/docs/guide.md");
    symlink(&inside, &alias).unwrap();
    let _cache = crate::fs::disk::Remembering::start();
    assert_eq!(paths::real_file(&alias), Some(inside));
    assert_eq!(paths::real_dir(&nested).as_ref(), Some(&nested));

    // Replacing only entries in a second-level directory leaves the resource root's own version
    // unchanged.
    fs::remove_file(&alias).unwrap();
    symlink(external, &alias).unwrap();
    fs::rename(&nested, m.roots.home.join("old")).unwrap();
    symlink(outside, &nested).unwrap();

    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    let (id, tree) = folder_tree::skill(&m.roots, &file, &file, &mut builder).unwrap();
    let tree = tree.unwrap();
    assert_eq!(builder.text(&id), Some("demo"));
    assert!(
        !tree
            .entries
            .iter()
            .any(|entry| matches!(entry.name.as_str(), "guide.md" | "external.md"))
    );
    assert_eq!(tree.files, 2);
    assert_eq!(builder.metas.len(), 2);
    assert_eq!(builder.entries.len(), 2);
    let valid = tree
        .entries
        .iter()
        .find(|entry| entry.name == "inside.md")
        .unwrap();
    assert_eq!(builder.text(valid.file.as_ref().unwrap()), Some("visible"));
}

#[test]
fn a_retargeted_member_cannot_borrow_a_previously_registered_source() {
    use std::os::unix::fs::symlink;

    let m = Machine::new();
    let root = m.roots.home.join("skill");
    fs::create_dir(&root).unwrap();
    let file = m.file("skill/SKILL.md", b"demo");
    let inside = m.file("skill/inside.md", b"visible");
    let external = m.file("external.md", b"outside");
    let alias = root.join("alias.md");
    let metadata = root.join("binary");
    symlink(&inside, &alias).unwrap();
    symlink(&inside, &metadata).unwrap();
    let _cache = crate::fs::disk::Remembering::start();
    let mut builder = Builder::new(&m.roots, Arc::new(NoPreferences));
    let old = builder.file(&alias);
    let binary = builder.metadata_file(&metadata);
    for path in [&alias, &metadata] {
        assert_eq!(paths::real_file(path).as_ref(), Some(&inside));
        fs::remove_file(path).unwrap();
        symlink(&external, path).unwrap();
    }
    let (_, tree) = folder_tree::skill(&m.roots, &file, &file, &mut builder).unwrap();
    let tree = tree.unwrap();
    assert_eq!(tree.files, 2);
    assert!(
        !tree
            .entries
            .iter()
            .filter_map(|e| e.file.as_ref())
            .any(|f| f == &old || f == &binary)
    );
    assert_eq!(builder.text(&old), Some("visible"));
}
