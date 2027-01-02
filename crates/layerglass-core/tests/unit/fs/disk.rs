#![allow(clippy::disallowed_methods)] // Tests write only in temporary directories.

use super::*;

#[test]
fn during_a_scan_a_path_is_asked_once_and_afterwards_every_time() {
    let _scope = crate::ReadScope::new(Some(vec![crate::MountedVolume {
        path: b"/".to_vec(),
        flags: crate::LOCAL_VOLUME_FLAG,
    }]));
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().canonicalize().unwrap().join("settings.json");
    {
        let _remembering = Remembering::start();
        assert_eq!(look(&path), Seen::Missing);
        std::fs::write(&path, "{}").expect("write");
        // During a scan, reuse the state seen on the first lookup of each path.
        assert_eq!(look(&path), Seen::Missing);
    }
    // After the scan ends, a fresh disk lookup should see the newly created file.
    assert_eq!(look(&path), Seen::File);
}

#[test]
fn a_whole_path_is_followed_once_during_a_scan() {
    let _scope = crate::ReadScope::new(Some(vec![crate::MountedVolume {
        path: b"/".to_vec(),
        flags: crate::LOCAL_VOLUME_FLAG,
    }]));
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let [first, second, link] = ["first", "second", "link"].map(|name| base.join(name));
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    std::os::unix::fs::symlink(&first, &link).unwrap();
    {
        let _remembering = Remembering::start();
        assert_eq!(paths::follow(&link).as_ref(), Some(&first));
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&second, &link).unwrap();
        assert_eq!(paths::follow(&link).as_ref(), Some(&first));
        let _fresh = Remembering::pause();
        assert_eq!(paths::follow(&link).as_ref(), Some(&second));
    }
    assert_eq!(paths::follow(&link).as_ref(), Some(&second));
}

#[test]
fn opening_a_file_rechecks_an_ancestor_changed_after_it_was_cached() {
    use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let local = base.join("local");
    let remote = base.join("remote");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::create_dir_all(&remote).unwrap();
    std::fs::write(local.join("config"), "local").unwrap();
    std::fs::write(remote.join("config"), "remote").unwrap();
    let _scope = ReadScope::new(Some(vec![
        MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        },
        MountedVolume {
            path: remote.as_os_str().as_encoded_bytes().to_vec(),
            flags: 0,
        },
    ]));
    let _remembering = Remembering::start();
    assert!(crate::fs::paths::real_file(&local.join("config")).is_some());
    std::fs::rename(&local, base.join("old")).unwrap();
    std::os::unix::fs::symlink(&remote, &local).unwrap();
    let read = crate::sources::text::read(&local.join("config"));
    assert_eq!(read.state, crate::model::FileState::Unreadable);
    assert!(read.text.is_empty());
}

#[test]
fn a_cached_sibling_never_grants_a_read_after_the_parent_becomes_remote() {
    use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let local = base.join("local");
    let remote = base.join("remote");
    for parent in [&local, &remote] {
        std::fs::create_dir(parent).unwrap();
        for file in ["a", "b"] {
            std::fs::write(parent.join(file), b"synthetic").unwrap();
        }
    }
    let _scope = ReadScope::new(Some(vec![
        MountedVolume {
            path: b"/".to_vec(),
            flags: LOCAL_VOLUME_FLAG,
        },
        MountedVolume {
            path: remote.as_os_str().as_encoded_bytes().to_vec(),
            flags: 0,
        },
    ]));
    let _scan = Remembering::start();
    let mut entries = read_scope::Entries::default();
    assert!(paths::reference(&local.join("a"), Seen::File, &mut entries).is_ok());
    std::fs::rename(&local, base.join("old")).unwrap();
    std::os::unix::fs::symlink(&remote, &local).unwrap();
    let file = local.join("b");
    // Classification can still see the old directory through an open handle. Reads must recheck the
    // entry path and can't use that classification as authorization.
    assert!(paths::reference(&file, Seen::File, &mut entries).is_ok());
    let read = crate::sources::text::read(&file);
    assert_eq!(read.state, crate::model::FileState::Unreadable);
    assert!(read.text.is_empty());
}

#[test]
fn a_link_moved_during_a_scan_is_not_read_until_the_next_one() {
    use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let (first, second, link) = (base.join("first"), base.join("second"), base.join("link"));
    std::fs::write(&first, b"first").unwrap();
    std::fs::write(&second, b"second").unwrap();
    std::os::unix::fs::symlink(&first, &link).unwrap();
    let scan = Remembering::start();
    assert_eq!(paths::real_file(&link), Some(first));
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&second, &link).unwrap();
    let read = crate::sources::text::read(&link);
    assert_eq!(read.state, crate::model::FileState::Unreadable);
    assert!(read.text.is_empty());
    drop(scan);
    assert_eq!(crate::sources::text::read(&link).text, "second");
}
