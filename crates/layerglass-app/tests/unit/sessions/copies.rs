#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use super::*;
use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};
use std::fs as disk;
use std::os::unix::fs::PermissionsExt;

#[test]
fn private_copies_clean_up_abandoned_directories_but_not_active_windows() {
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let data = root.join("data");
    let old = data.join(FOLDER).join("copy-300-20");
    disk::create_dir_all(&old).unwrap();
    disk::write(old.join(MAIN), "stale").unwrap();
    let source = root.join("source");
    disk::write(&source, "fake").unwrap();
    let db = File::open(&source).unwrap();
    let one = Copies(data.clone()).copy(&db, Some(&db)).unwrap();
    let path = one.as_ref().as_ref().to_owned();
    let folder = path.parent().unwrap();
    assert!(!old.exists());
    assert_eq!(disk::read_to_string(&path).unwrap(), "fake");
    assert!(folder.join(WAL).is_file());
    assert!(!folder.join("session.db-shm").exists());
    for (path, mode) in [
        (&path as &Path, 0o600),
        (folder, 0o700),
        (folder.parent().unwrap(), 0o700),
    ] {
        assert_eq!(
            disk::metadata(path).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
    let two = Copies(data.clone()).copy(&db, None).unwrap();
    assert!(path.exists());
    drop(two);
    assert!(path.exists());
    drop(one);
    assert!(!folder.exists());
    let dir = File::open(&data).unwrap();
    assert!(matches!(
        full_copy(&db, &dir, "big", MAX_COPY + 1),
        Err(SessionError::TooLarge)
    ));
    assert!(!data.join("big").exists());
    // The second copy must start at the beginning even though the same file has already been read
    // to the end.
    let opened = File::open(&source).unwrap();
    for name in ["small", "again"] {
        full_copy(&opened, &dir, name, 4).unwrap();
        assert_eq!(disk::read_to_string(data.join(name)).unwrap(), "fake");
    }
}

#[test]
fn session_errors_keep_their_kind_and_only_copy_errors_include_system_text() {
    use crate::LayerglassError;
    assert!(matches!(
        LayerglassError::from(SessionError::Busy),
        LayerglassError::SessionDatabaseBusy
    ));
    assert!(matches!(
        LayerglassError::from(SessionError::TooLarge),
        LayerglassError::SessionDatabaseTooLarge
    ));
    assert!(matches!(
        LayerglassError::from(SessionError::Records),
        LayerglassError::SessionRecordsUnreadable
    ));
    let reason = io::Error::from(io::ErrorKind::PermissionDenied);
    let expected = reason.to_string();
    assert!(
        matches!(LayerglassError::from(SessionError::Copy(reason)),LayerglassError::SessionCopyFailed{detail} if detail==expected)
    );
}
