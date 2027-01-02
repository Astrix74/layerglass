#![allow(clippy::disallowed_methods)] // Tests write only in temporary directories.

use super::*;

fn roots() -> Roots {
    Roots {
        home: PathBuf::from("/Users/you"),
        user_name: None,
        system: PathBuf::from("/"),
        added: Vec::new(),
    }
}

#[test]
fn shows_home_paths_with_a_tilde() {
    let r = roots();
    assert_eq!(
        r.display(Path::new("/Users/you/.claude/CLAUDE.md")),
        "~/.claude/CLAUDE.md"
    );
    assert_eq!(r.display(Path::new("/Users/you")), "~");
    assert_eq!(r.display(Path::new("/Library/x")), "/Library/x");
}

#[test]
fn shows_system_paths_from_slash_under_a_test_root() {
    let r = Roots {
        home: PathBuf::from("/tmp/t/home"),
        user_name: None,
        system: PathBuf::from("/tmp/t/system"),
        added: Vec::new(),
    };
    assert_eq!(
        r.display(Path::new("/tmp/t/system/Library/x")),
        "/Library/x"
    );
}

#[test]
fn resolves_tilde_absolute_and_relative_paths() {
    let r = roots();
    let base = Path::new("/Users/you/.claude");
    assert_eq!(
        r.resolve("~/notes/a.md", base),
        PathBuf::from("/Users/you/notes/a.md")
    );
    assert_eq!(r.resolve("/etc/x.md", base), PathBuf::from("/etc/x.md"));
    assert_eq!(
        r.resolve("../notes/./a.md", base),
        PathBuf::from("/Users/you/notes/a.md")
    );
}

#[test]
fn a_network_location_is_told_by_its_first_folder_however_it_is_cased() {
    for path in [
        "/net/host/x.md",
        "/NET/host/x.md",
        "/Network/Servers/x",
        "/network/servers/x",
        "/net",
    ] {
        assert!(is_network(Path::new(path)), "{path}");
    }
    for path in [
        "/netdata/x.md",
        "/Users/you/net/x.md",
        "net/x.md",
        "/Networking/x",
    ] {
        assert!(!is_network(Path::new(path)), "{path}");
    }
}

#[test]
fn ancestor_lookup_stops_at_each_explicit_fixture_root() {
    let r = Roots {
        home: PathBuf::from("/temporary/home"),
        user_name: None,
        system: PathBuf::from("/temporary/system"),
        added: vec![PathBuf::from("/temporary/extra")],
    };
    for root in [&r.home, &r.system, &r.added[0]] {
        let child = root.join("work/inside");
        assert_eq!(
            r.ancestors(&child).collect::<Vec<_>>(),
            [
                child.as_path(),
                child.parent().expect("parent"),
                root.as_path()
            ]
        );
    }
    assert!(r.ancestors(Path::new("/outside/work")).next().is_none());
    assert!(
        r.ancestors(Path::new("/temporary/home/../../outside"))
            .next()
            .is_none()
    );
}

#[test]
fn missing_paths_are_judged_after_links() {
    let _scope = crate::ReadScope::new(Some(vec![crate::MountedVolume {
        path: b"/".to_vec(),
        flags: crate::LOCAL_VOLUME_FLAG,
    }]));
    let temp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    std::fs::create_dir(root.join("real")).unwrap();
    std::fs::write(root.join("real/file"), "").unwrap();
    std::os::unix::fs::symlink(root.join("real"), root.join("linked")).unwrap();
    std::os::unix::fs::symlink(root.join("gone"), root.join("broken")).unwrap();
    assert!(!missing(&root.join("linked/file")));
    for name in ["linked/other", "broken", "broken/file", "gone"] {
        assert!(missing(&root.join(name)), "{name}");
    }
}

#[test]
fn real_roots_keep_project_ancestors_outside_home() {
    let r = roots();
    let chain = r
        .ancestors(Path::new("/Volumes/work/project"))
        .collect::<Vec<_>>();
    assert_eq!(chain.last(), Some(&PathBuf::from("/")));
}
