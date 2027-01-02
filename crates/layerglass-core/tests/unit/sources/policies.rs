//! Uses sample rules to test traversal depth, hidden directories, package entry points, and links
//! independently of any tool.
#![allow(clippy::disallowed_methods)]
use super::{Discovery, Format, Inventory, TreeRules, tree::Package};
use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots, model::declaration::Category};

/// Searches up to six directory levels for skills. Checks only first-level files for subagents and
/// doesn't follow links.
fn example(scan: &mut Discovery<'_>) {
    for dir in ["skill", "skills"] {
        scan.tree(
            dir,
            Category::Skills,
            TreeRules {
                max_depth: Some(6),
                hidden: false,
                skip: &["node_modules", "venv", "__pycache__"],
                accepts: |path, depth| depth == 0 || path.ends_with("SKILL.md"),
                package: Some(Package {
                    marker: "SKILL.md",
                    descend: |_, _| false,
                }),
                ..TreeRules::new(&[".md"])
            },
        );
    }
    scan.tree(
        "agents",
        Category::Agents,
        TreeRules {
            max_depth: Some(0),
            follow_links: false,
            ignore_case: true,
            ..TreeRules::new(&[".md", ".markdown"])
        },
    );
}

fn inventory(names: &[&str]) -> Inventory {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        system: base.join("system"),
        user_name: None,
        added: vec![],
    };
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    std::fs::create_dir_all(&roots.system).unwrap();
    for name in names {
        let path = roots.home.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "example").unwrap();
    }
    #[cfg(unix)]
    if roots.home.join("agents").exists() {
        std::os::unix::fs::symlink("x.md", roots.home.join("agents/link.md")).unwrap();
    }
    Inventory::collect(
        &roots,
        None,
        None,
        None,
        &|_, _| Format::ByExtension,
        &mut Default::default(),
        example,
    )
}

#[test]
fn root_files_hidden_names_packages_and_depth_are_independent() {
    let wanted = [
        "skill/single.md",
        "skills/a/b/c/d/e/f/SKILL.md",
        "skills/pkg/SKILL.md",
    ];
    let mut names = wanted.to_vec();
    names.extend([
        "skills/.hidden.md",
        "skills/.hidden/SKILL.md",
        "skills/venv/SKILL.md",
        "skills/pkg/nested/SKILL.md",
        "skills/a/other.md",
        "skills/b/b/c/d/e/f/g/SKILL.md",
    ]);
    let result = inventory(&names);
    assert!(!result.incomplete);
    assert_eq!(result.files.len(), wanted.len());
    for path in wanted {
        assert!(result.paths.iter().any(|p| p.ends_with(path)));
    }
    let root = inventory(&["skill/SKILL.md", "skill/shadow.md", "skill/sub/SKILL.md"]);
    assert_eq!(root.files.len(), 1);
    assert!(root.paths[0].ends_with("skill/SKILL.md"));
}

#[test]
fn direct_files_can_use_two_suffixes_and_reject_links() {
    let result = inventory(&[
        "agents/x.md",
        "agents/y.MARKDOWN",
        "agents/z.txt",
        "agents/nested/y.md",
    ]);
    assert_eq!(result.files.len(), 2);
    assert!(result.paths[0].ends_with("x.md"));
    assert!(result.paths[1].ends_with("y.MARKDOWN"));
}

#[test]
fn a_desktop_skipped_terminal_file_does_not_get_a_registration_index() {
    let machine = crate::machine::Machine::new();
    machine.file("terminal.json", b"{}");
    Inventory::collect(
        &machine.roots,
        None,
        None,
        Some(super::Client {
            desktop: true,
            version: None,
        }),
        &|_, _| Format::ByExtension,
        &mut Default::default(),
        |scan| {
            assert_eq!(
                scan.register_file_index("terminal.json", Category::TerminalSettings),
                None
            );
            assert!(scan.catalog.files.is_empty());
            assert_eq!(
                scan.register_file_index("terminal.json", Category::Settings),
                Some(0)
            );
        },
    );
}
