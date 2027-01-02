//! Checks that each disk read gets a fresh in-memory mount table from the native callback. File
//! reads, secret reveals, and the app's own preferences all honor the same table.

mod test_mac;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use layerglass_app::{
    Appearance, Core, MountedVolumes, Preferences, read_preferences, save_preferences,
};
use layerglass_core::model::FileState;
use layerglass_core::{LOCAL_VOLUME_FLAG, MountedVolume};
use test_mac::Mac;

#[derive(Default)]
struct Volumes {
    rows: Mutex<Option<Vec<MountedVolume>>>,
    calls: AtomicUsize,
}

impl Volumes {
    fn local() -> Arc<Self> {
        Arc::new(Self {
            rows: Mutex::new(Some(vec![row(Path::new("/"), true)])),
            calls: AtomicUsize::new(0),
        })
    }

    fn remote(&self, path: &Path) {
        *self.rows.lock().unwrap() = Some(vec![row(Path::new("/"), true), row(path, false)]);
    }
}

impl MountedVolumes for Volumes {
    fn volumes(&self) -> Option<Vec<MountedVolume>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.rows.lock().unwrap().clone()
    }
}

fn row(path: &Path, local: bool) -> MountedVolume {
    MountedVolume {
        path: path.as_os_str().as_encoded_bytes().to_vec(),
        flags: if local { LOCAL_VOLUME_FLAG } else { 0 },
    }
}

fn core(mac: &Mac, volumes: Arc<Volumes>) -> Core {
    Core::with_roots(mac.roots.clone(), mac.data.clone(), volumes)
}

#[test]
fn each_top_level_read_uses_one_fresh_table() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", r#"{"apiKey":"private-sentinel"}"#);
    let volumes = Volumes::local();
    let core = core(&mac, Arc::clone(&volumes));
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    assert_eq!(volumes.calls.load(Ordering::SeqCst), 1);
    let file = report
        .files
        .iter()
        .find(|file| file.path == "~/.claude/settings.json")
        .unwrap();
    let view = snapshot.read_file(file.id.clone(), None).unwrap();
    assert_eq!(view.state, FileState::Text);
    assert_eq!(volumes.calls.load(Ordering::SeqCst), 2);

    // The snapshot keeps the callback alive after `Core` is released. It doesn't reuse the mount
    // state from the scan.
    drop(core);
    volumes.remote(&mac.path(".claude"));
    assert!(matches!(
        snapshot.read_file(file.id.clone(), None),
        Err(layerglass_app::LayerglassError::FileChanged { .. })
    ));
    assert!(
        snapshot
            .reveal_secret(file.id.clone(), 0, view.revision)
            .is_err()
    );
    let setups = report
        .tools
        .iter()
        .flat_map(|tool| tool.setups.iter().map(|s| s.id.clone()))
        .collect();
    assert!(
        snapshot
            .search_text(setups, vec!["apiKey".to_owned()])
            .is_empty()
    );
    assert_eq!(volumes.calls.load(Ordering::SeqCst), 5);
}

#[test]
fn an_update_snapshot_keeps_the_same_live_volume_provider() {
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "# sentinel");
    let volumes = Volumes::local();
    let core = core(&mac, Arc::clone(&volumes));
    core.scan().unwrap();
    let snapshot = core.update(Vec::new()).unwrap().snapshot;
    let report = snapshot.report();
    let file = report
        .files
        .iter()
        .find(|file| file.path == "~/.claude/CLAUDE.md")
        .unwrap();
    drop(core);
    *volumes.rows.lock().unwrap() = None;
    assert!(matches!(
        snapshot.read_file(file.id.clone(), None),
        Err(layerglass_app::LayerglassError::FileChanged { .. })
    ));
    assert_eq!(volumes.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn missing_and_invalid_tables_never_read_configuration_or_preferences() {
    let mac = Mac::new();
    mac.home(".claude/CLAUDE.md", "# sentinel");
    mac.save_preferences(&Preferences {
        appearance: Appearance::Dark,
        ..Preferences::default()
    })
    .unwrap();
    for rows in [
        None,
        Some(vec![]),
        Some(vec![row(Path::new("relative"), true)]),
    ] {
        let volumes = Arc::new(Volumes {
            rows: Mutex::new(rows),
            ..Volumes::default()
        });
        assert!(read_preferences(&mac.data, volumes.as_ref()).is_err());
        assert!(save_preferences(&mac.data, volumes.as_ref(), &Preferences::default()).is_err());
        let core = core(&mac, volumes);
        assert!(core.scan().unwrap().report().files.is_empty());
    }
    assert_eq!(mac.preferences().appearance, Appearance::Dark);
}

#[test]
fn remote_symlink_targets_and_added_folders_are_refused() {
    let mac = Mac::new();
    let outside = mac.home("remote/settings.json", r#"{"model":"remote-sentinel"}"#);
    std::fs::create_dir_all(mac.path(".claude")).unwrap();
    std::os::unix::fs::symlink(&outside, mac.path(".claude/settings.json")).unwrap();
    let volumes = Volumes::local();
    volumes.remote(&mac.path("remote"));
    let core = core(&mac, Arc::clone(&volumes));
    let snapshot = core.scan().unwrap();
    let report = snapshot.report();
    assert!(
        report
            .files
            .iter()
            .all(|file| file.state != FileState::Text)
    );
    assert!(
        core.add_folder(mac.path("remote").to_string_lossy().into_owned())
            .is_err()
    );
    assert!(!mac.data.exists());
}

#[test]
fn remote_app_data_is_not_read_or_moved_as_broken_json() {
    let mac = Mac::new();
    mac.save_preferences(&Preferences {
        appearance: Appearance::Dark,
        ..Preferences::default()
    })
    .unwrap();
    let volumes = Volumes::local();
    volumes.remote(&mac.data);
    assert!(read_preferences(&mac.data, volumes.as_ref()).is_err());
    assert!(save_preferences(&mac.data, volumes.as_ref(), &Preferences::default()).is_err());
    assert!(!mac.data.join("preferences.json.unreadable").exists());
    assert_eq!(mac.preferences().appearance, Appearance::Dark);
}

#[test]
fn retiring_a_configuration_blocks_file_reads_and_all_future_scans_before_mount_access() {
    let mac = Mac::new();
    mac.home(".claude/settings.json", r#"{"apiKey":"private-sentinel"}"#);
    let volumes = Volumes::local();
    let core = Arc::new(core(&mac, Arc::clone(&volumes)));
    let snapshot = core.scan().unwrap();
    let file = snapshot
        .report()
        .files
        .into_iter()
        .find(|f| f.path == "~/.claude/settings.json")
        .unwrap()
        .id;
    assert!(snapshot.read_file(file.clone(), None).is_ok());
    let before = volumes.calls.load(Ordering::SeqCst);
    core.retire();
    core.look_again();
    core.finish_watching();
    assert!(snapshot.read_file(file.clone(), None).is_err());
    assert!(snapshot.file_page(file.clone(), 0, true).is_err());
    assert!(snapshot.reveal_secret(file, 0, String::new()).is_err());
    assert!(core.scan().is_err());
    assert!(
        core.preview_project(mac.path(".claude").display().to_string())
            .is_err()
    );
    assert!(core.update(vec![]).is_err());
    assert_eq!(before, volumes.calls.load(Ordering::SeqCst));
}
