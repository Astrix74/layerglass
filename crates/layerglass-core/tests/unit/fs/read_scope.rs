use super::*;

fn mount(path: &str, local: bool) -> MountedVolume {
    MountedVolume {
        path: path.as_bytes().to_vec(),
        flags: if local { LOCAL_VOLUME_FLAG } else { 0 },
    }
}

#[test]
fn no_scope_or_incomplete_table_never_allows_a_path() {
    assert!(!allows(Path::new("/")));
    for rows in [
        None,
        Some(vec![]),
        Some(vec![mount("relative", true)]),
        Some(vec![mount("/../remote", false)]),
        Some(vec![MountedVolume {
            path: vec![255],
            flags: 0,
        }]),
    ] {
        let _scope = ReadScope::new(rows);
        assert!(!allows(Path::new("/tmp/settings.json")));
    }
}

#[test]
fn a_remote_ancestor_wins_over_a_nested_local_mount() {
    let _scope = ReadScope::new(Some(vec![
        mount("/", true),
        mount("/mnt/remote", false),
        mount("/mnt/remote/local", true),
    ]));
    assert!(!allows(Path::new("/mnt/remote/local/config")));
    assert!(allows(Path::new("/mnt/remotely/config")));
    assert!(!allows(Path::new("relative")));
}

#[test]
fn an_unknown_volume_never_falls_back_to_local() {
    let _scope = ReadScope::new(Some(vec![mount("/known", true)]));
    assert!(!allows(Path::new("/elsewhere/config")));
}

#[test]
fn nested_scopes_restore_the_previous_table_and_reuse_one_callback() {
    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    {
        let _reuse = ReadScope::start_with(|| panic!("outer scope must be reused"));
        assert!(allows(Path::new("/tmp/config")));
        let _blocked = ReadScope::new(None);
        assert!(!allows(Path::new("/tmp/config")));
    }
    assert!(allows(Path::new("/tmp/config")));
    assert!(
        !std::thread::spawn(|| allows(Path::new("/tmp/config")))
            .join()
            .unwrap()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn volume_aliases_cannot_bypass_the_remote_mount() {
    let _scope = ReadScope::new(Some(vec![
        mount("/", true),
        mount("/Volumes/CAFÉ/straße/Σ", false),
    ]));
    assert!(!allows(Path::new("/volumes/cafe\u{301}/STRASSE/ς/config")));
    assert!(!allows(Path::new(
        "/volumes/cafe\u{301}/STRA\u{200d}SSE/ς/config"
    )));
    assert!(allows(Path::new("/volumes/cafe/config")));
    assert!(!allows(Path::new("/n\u{200d}et/host/config")));
    assert!(!allows(Path::new("/Net\u{200d}work/host/config")));
}

#[test]
fn an_invalid_row_invalidates_even_an_otherwise_local_table() {
    let _scope = ReadScope::new(Some(vec![mount("/", true), mount("bad\0path", false)]));
    assert!(!allows(Path::new("/tmp/config")));
}

#[test]
fn the_cloud_placeholder_bit_is_independent_of_other_metadata_flags() {
    assert!(!dataless_flags(0));
    assert!(!dataless_flags(0x0000_8000));
    assert!(dataless_flags(0x4000_0000));
    assert!(dataless_flags(0x4000_8000));
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test creates the byte limit fixture only in a temporary directory"
)]
fn the_same_descriptor_is_used_and_the_limit_includes_the_last_byte() {
    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let path = root.join("example");
    std::fs::write(&path, b"12345").unwrap();
    assert_eq!(read_local_file_with_limit(&path, 5).unwrap(), b"12345");
    assert_eq!(
        read_local_file_with_limit(&path, 4).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(open_local_directory(&path).is_err());
    let directory = open_local_directory(&root).unwrap();
    assert_eq!(
        read_local_entry(&directory, OsStr::new("example"), 5).unwrap(),
        b"12345"
    );
    assert!(read_local_entry(&directory, OsStr::new("../example"), 5).is_err());
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test changes search permissions only on a temporary directory"
)]
fn a_searchable_parent_is_enough_to_read_a_known_file() {
    use std::os::unix::fs::PermissionsExt as _;

    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    let root = tempfile::tempdir().unwrap();
    let parent = root.path().canonicalize().unwrap().join("searchable");
    std::fs::create_dir(&parent).unwrap();
    let file = parent.join("example");
    std::fs::write(&file, b"value").unwrap();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o100)).unwrap();
    let result = read_local_file_with_limit(&file, 16);
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(result.unwrap(), b"value");
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test replaces one regular file with another in a temporary directory"
)]
fn a_resolved_entry_must_still_be_the_same_object_when_opened() {
    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let path = root.join("example");
    let next = root.join("replacement");
    std::fs::write(&path, b"old").unwrap();
    std::fs::write(&next, b"new").unwrap();

    let mut entries = Entries::default();
    let (real, _) = paths::follow_existing(&path, &mut entries).unwrap();
    std::fs::rename(&next, &path).unwrap();
    assert_eq!(
        entries
            .open(&real, FileType::RegularFile)
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(read_local_file_with_limit(&real, 8).unwrap(), b"new");
}

/// Writes `text` to `root/a/b/example` and returns that path.
#[allow(
    clippy::disallowed_methods,
    reason = "the test writes only to a temporary directory"
)]
fn nested(root: &Path, text: &str) -> PathBuf {
    let folder = root.join("a/b");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("example"), text).unwrap();
    folder.join("example")
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test replaces an intermediate directory inside a temporary directory"
)]
fn a_folder_replaced_during_one_scope_is_opened_again() {
    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let path = nested(&root, "old");
    let sibling = root.join("a/b/other");
    std::fs::write(&sibling, "other").unwrap();
    assert_eq!(read_local_file_with_limit(&path, 8).unwrap(), b"old");
    assert_eq!(read_local_file_with_limit(&sibling, 8).unwrap(), b"other");

    // The previous lookup opened a and a/b. After replacing a, reading the same path must return
    // the new file's contents and never those of the old directory.
    std::fs::rename(root.join("a"), root.join("moved")).unwrap();
    nested(&root, "new");
    assert_eq!(read_local_file_with_limit(&path, 8).unwrap(), b"new");
    assert_eq!(
        open_regular(&sibling).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test replaces a directory with a symbolic link inside a temporary directory"
)]
fn a_folder_swapped_for_a_link_during_one_scope_is_never_entered_directly() {
    let _scope = ReadScope::new(Some(vec![mount("/", true)]));
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let path = nested(&root, "inside");
    nested(&root.join("outside"), "outside");
    assert!(open_regular(&path).is_ok());

    std::fs::rename(root.join("a"), root.join("moved")).unwrap();
    std::os::unix::fs::symlink(root.join("outside/a"), root.join("a")).unwrap();
    // Refuse to open a previously resolved path if a symbolic link appears in it. Resolve it again
    // to reach the link target.
    assert_eq!(
        open_regular(&path).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(read_local_file_with_limit(&path, 8).unwrap(), b"outside");
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test writes only to a temporary directory"
)]
fn opened_folders_stay_with_the_scope_that_allowed_them() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let path = nested(&root, "text");
    let _outer = ReadScope::new(Some(vec![mount("/", true)]));
    assert!(read_local_file_with_limit(&path, 8).is_ok());
    {
        // When the mount table changes, don't reuse directories opened in the outer scope.
        let remote = root.join("a");
        let _inner = ReadScope::new(Some(vec![
            mount("/", true),
            mount(remote.to_str().unwrap(), false),
        ]));
        assert!(take_levels().is_empty());
        assert_eq!(
            read_local_file_with_limit(&path, 8).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
    assert!(read_local_file_with_limit(&path, 8).is_ok());
}
