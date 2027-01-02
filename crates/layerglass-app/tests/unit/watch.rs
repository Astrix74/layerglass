//! Checks that structural changes never count as single-file writes even if system events coalesce,
//! overflow, or lack a path.

use super::*;
use notify::event::Flag;

#[test]
fn bounded_wake_keeps_full_refresh_when_notifications_overlap() {
    let (wake, channel) = sync_channel(1);
    let requests = Requests {
        wake,
        pending: Arc::new(Mutex::new(None)),
    };
    for _ in 0..1000 {
        requests.push(Refresh::File("a".into()));
    }
    assert_eq!(
        requests.pending.lock().unwrap().as_ref(),
        Some(&Refresh::File("a".into()))
    );
    requests.push(Refresh::File("b".into()));
    requests.push(Refresh::File("a".into()));
    assert_eq!(requests.pending.lock().unwrap().take(), Some(Refresh::All));
    assert!(channel.try_recv().is_ok());
    assert!(channel.try_recv().is_err());
}

#[test]
fn dropped_events_and_unknown_paths_require_full_refresh_even_with_no_watches() {
    assert_eq!(
        request_for(Ok(Event::new(EventKind::Any).set_flag(Flag::Rescan)), &[]),
        Some(Refresh::All)
    );
    assert_eq!(
        request_for(Err(notify::Error::generic("lost")), &[]),
        Some(Refresh::All)
    );
    assert_eq!(
        request_for(Ok(Event::new(EventKind::Any)), &[]),
        Some(Refresh::All)
    );
    assert_eq!(
        request_for(
            Ok(Event::new(EventKind::Modify(ModifyKind::Metadata(
                MetadataKind::AccessTime
            )))),
            &[]
        ),
        None
    );
}

#[cfg(unix)]
#[test]
fn a_mac_save_coalesces_but_rename_permissions_and_multiple_targets_force_discovery() {
    use notify::event::{DataChange, RenameMode};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let home = root.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    let path = home.join(".claude/CLAUDE.md");
    std::fs::write(&path, "# fixture").unwrap();
    let _scope = layerglass_core::ReadScope::new(Some(vec![layerglass_core::MountedVolume {
        path: b"/".to_vec(),
        flags: layerglass_core::LOCAL_VOLUME_FLAG,
    }]));
    let roots = layerglass_core::Roots {
        home,
        system: root.join("system"),
        user_name: None,
        added: Vec::new(),
    };
    let watched = layerglass_core::scan(&roots).watch_paths();
    let change = |kind| Event::new(kind).add_path(path.clone());
    for kind in [
        EventKind::Create(CreateKind::File),
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended)),
        EventKind::Modify(ModifyKind::Data(DataChange::Content)),
    ] {
        assert_eq!(
            request_for(Ok(change(kind)), &watched),
            Some(Refresh::File(path.clone()))
        );
    }
    for kind in [
        ModifyKind::Metadata(MetadataKind::Permissions),
        ModifyKind::Name(RenameMode::Any),
    ] {
        assert_eq!(
            request_for(Ok(change(EventKind::Modify(kind))), &watched),
            Some(Refresh::All)
        );
    }
    assert_eq!(
        request_for(
            Ok(change(EventKind::Modify(ModifyKind::Any)).add_path(root.join("next"))),
            &watched
        ),
        Some(Refresh::All)
    );
}

// Retire the core after the debounce thread takes the request but before it acquires the read lock.
// Cover both full and single-file refreshes.
#[test]
fn queued_refresh_after_retirement_never_reopens_mounts_or_notifies() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Counter(AtomicUsize);
    impl crate::MountedVolumes for Counter {
        fn volumes(&self) -> Option<Vec<layerglass_core::MountedVolume>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Some(vec![layerglass_core::MountedVolume {
                path: b"/".to_vec(),
                flags: layerglass_core::LOCAL_VOLUME_FLAG,
            }])
        }
    }
    struct Unexpected;
    impl ChangeListener for Unexpected {
        fn changed(&self) {
            panic!("retired listener must stay silent")
        }
    }
    for full in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let roots = layerglass_core::Roots {
            home: base.join("home"),
            user_name: None,
            system: base.join("system"),
            added: vec![],
        };
        std::fs::create_dir_all(roots.home.join(".claude")).unwrap();
        std::fs::create_dir_all(&roots.system).unwrap();
        let file = roots.home.join(".claude/CLAUDE.md");
        std::fs::write(&file, "initial").unwrap();
        let volumes = Arc::new(Counter(AtomicUsize::new(0)));
        let core = Core::with_roots(roots, base.join("data"), volumes.clone());
        core.scan().unwrap();
        let before = volumes.0.load(Ordering::SeqCst);
        core.window.listen(Arc::new(Unexpected));
        let reading = core.reading();
        let turn = reading.turn();
        let (wake, asked) = sync_channel(1);
        let pending = Arc::new(Mutex::new(None));
        let requests = Requests {
            wake,
            pending: pending.clone(),
        };
        requests.push(if full {
            Refresh::All
        } else {
            Refresh::File(file)
        });
        let weak = Arc::downgrade(&reading);
        let worker = std::thread::spawn(move || read_when_asked(&weak, &asked, &pending));
        let deadline = Instant::now() + Duration::from_secs(5);
        while requests.pending.lock().unwrap().is_some() {
            assert!(
                Instant::now() < deadline,
                "the worker did not take the request"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        core.retire();
        drop(requests);
        drop(turn);
        worker.join().unwrap();
        assert_eq!(volumes.0.load(Ordering::SeqCst), before);
    }
}

#[test]
fn losing_a_watch_refreshes_once_and_repeated_registration_failures_do_not_wake_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let _scope = layerglass_core::ReadScope::new(Some(vec![layerglass_core::MountedVolume {
        path: b"/".to_vec(),
        flags: layerglass_core::LOCAL_VOLUME_FLAG,
    }]));
    let roots = layerglass_core::Roots {
        home: root.join("home"),
        system: root.join("system"),
        user_name: None,
        added: vec![],
    };
    std::fs::create_dir_all(roots.home.join(".claude")).unwrap();
    std::fs::write(roots.home.join(".claude/CLAUDE.md"), "test").unwrap();
    let mut path = layerglass_core::scan(&roots).watch_paths().pop().unwrap();
    path.path = root.join("missing");
    let wanted = vec![path];
    let (wake, asked) = sync_channel(1);
    let again = Requests {
        wake,
        pending: Arc::default(),
    };
    let watched = Arc::default();
    let mut watching = Watching {
        watcher: system_watcher(&again, &watched),
        #[cfg(target_os = "macos")]
        direct: None,
        watched,
        again,
        registered: true,
    };
    assert!(watching.is_available());
    watching.follow(wanted.clone());
    assert!(!watching.is_available());
    assert!(
        asked.try_recv().is_ok(),
        "the directory vanished after scanning"
    );
    assert_eq!(
        watching.again.pending.lock().unwrap().take(),
        Some(Refresh::All)
    );
    assert!(asked.try_recv().is_err());
    for _ in 0..3 {
        watching.follow(wanted.clone());
        assert!(!watching.is_available());
        assert_eq!(*watching.watched.lock().unwrap(), wanted);
        assert!(asked.try_recv().is_err());
    }
    std::fs::create_dir(&wanted[0].path).unwrap();
    watching.follow(wanted.clone());
    assert!(watching.is_available());
    assert!(asked.try_recv().is_ok());
    watching.follow(wanted);
    assert!(asked.try_recv().is_err());
}
