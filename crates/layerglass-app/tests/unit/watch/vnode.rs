//! Tests native file watching without relying on FSEvents. Repeatedly replaces configuration in a
//! temporary home folder and checks shutdown behavior on revocation.

use super::*;
use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, Roots, scan};
use std::fs;
use std::sync::{Arc, Mutex, mpsc::sync_channel};
use std::time::Duration;

#[test]
fn object_notifications_rearm_after_each_atomic_replace_and_release_on_volume_loss() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        user_name: None,
        system: base.join("system"),
        added: vec![],
    };
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let config = roots.home.join(".claude");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&roots.system).unwrap();
    let path = config.join("settings.json");
    fs::write(&path, "{}").unwrap();
    let mut guard = None;
    for text in ["{", "{}", "{", "{}"] {
        let current = scan(&roots);
        assert_eq!(current.configuration_events().identities().count(), 1);
        let (wake, asked) = sync_channel(1);
        let requests = Requests {
            wake,
            pending: Arc::new(Mutex::new(None)),
        };
        DirectWatch::follow(&mut guard, &current, &requests);
        let id = guard
            .as_ref()
            .unwrap()
            .worker
            .as_ref()
            .unwrap()
            .thread()
            .id();
        DirectWatch::follow(&mut guard, &current, &requests);
        assert_eq!(
            guard
                .as_ref()
                .unwrap()
                .worker
                .as_ref()
                .unwrap()
                .thread()
                .id(),
            id
        );
        fs::write(config.join("next"), text).unwrap();
        fs::rename(config.join("next"), &path).unwrap();
        asked
            .recv_timeout(Duration::from_secs(2))
            .expect("the old file object alone should trigger a notification");
        assert_eq!(*requests.pending.lock().unwrap(), Some(Refresh::All));
        assert!(current.configuration_events().identities().next().is_none());
    }
    let latest = scan(&roots);
    let _denied = ReadScope::new(None);
    assert!(latest.configuration_events().identities().next().is_none());
    let (wake, _) = sync_channel(1);
    DirectWatch::follow(
        &mut guard,
        &latest,
        &Requests {
            wake,
            pending: Arc::new(Mutex::new(None)),
        },
    );
    assert!(guard.is_none());
}

#[test]
fn a_second_replacement_while_handing_off_requests_a_new_scan_even_at_the_same_path() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let roots = Roots {
        home: base.join("home"),
        user_name: None,
        system: base.join("system"),
        added: vec![],
    };
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let dir = roots.home.join(".claude");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&roots.system).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, "{}").unwrap();
    let stale = scan(&roots);
    fs::write(dir.join("new"), "{").unwrap();
    fs::rename(dir.join("new"), &path).unwrap();
    let (wake, asked) = sync_channel(1);
    let requests = Requests {
        wake,
        pending: Arc::new(Mutex::new(None)),
    };
    let mut guard = None;
    DirectWatch::follow(&mut guard, &stale, &requests);
    assert!(guard.is_none());
    asked
        .try_recv()
        .expect("the rescan should start without waiting for a directory notification");
    assert_eq!(requests.pending.lock().unwrap().take(), Some(Refresh::All));
    let latest = scan(&roots);
    DirectWatch::follow(&mut guard, &latest, &requests);
    assert!(guard.is_some());
    assert!(asked.try_recv().is_err());
    // Write a fixed length in place. A truncation event and a content event from the same save
    // mustn't count as two independent writes.
    use std::os::unix::fs::FileExt;
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    for byte in [b'}', b'{'] {
        file.write_all_at(&[byte], 0).unwrap();
        asked
            .recv_timeout(Duration::from_secs(2))
            .expect("each in-place write should wake the watcher");
        assert_eq!(requests.pending.lock().unwrap().take(), Some(Refresh::All));
    }
    drop(guard);
    file.write_all_at(b"}", 0).unwrap();
    assert!(asked.try_recv().is_err());
    assert!(requests.pending.lock().unwrap().is_none());
}
