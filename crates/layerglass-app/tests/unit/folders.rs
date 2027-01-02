use super::*;
use std::fs;

struct LocalVolumes;

impl crate::MountedVolumes for LocalVolumes {
    fn volumes(&self) -> Option<Vec<layerglass_core::MountedVolume>> {
        Some(vec![layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        }])
    }
}

#[test]
fn folder_result_uses_the_same_latest_snapshot_for_its_optional_setup() {
    let temporary = tempfile::tempdir().expect("temporary root");
    let base = temporary
        .path()
        .canonicalize()
        .expect("canonical temporary root");
    let roots = layerglass_core::Roots {
        home: base.join("home"),
        user_name: None,
        system: base.join("system"),
        added: Vec::new(),
    };
    let folder = roots.home.join("other");
    fs::create_dir_all(&folder).expect("fixture folder");
    fs::create_dir_all(&roots.system).expect("fixture system");
    fs::write(folder.join("settings.json"), "{}").expect("fixture settings");
    let core = Core::with_roots(roots, base.join("data"), Arc::new(LocalVolumes));
    core.scan().unwrap();
    let added = core
        .add_folder(folder.to_string_lossy().into_owned())
        .expect("added");
    let older = Arc::clone(&added.snapshot.scan);
    let old_scan = Arc::downgrade(&older);
    let old_report = Arc::downgrade(&core.window.handed().as_ref().expect("first report").report);
    assert!(added.setup.is_some());

    fs::remove_dir_all(&folder).expect("remove fixture folder");
    core.read_again().unwrap();
    let newer = core.last().unwrap();
    let result = core.added_folder_result(&folder).unwrap();
    drop(older);
    assert!(Arc::ptr_eq(&result.snapshot.scan, &newer));
    assert!(result.setup.is_none());

    // Active readers can still use the old version. Once the last reader exits, neither lock in
    // `Core` may retain the old data.
    assert!(old_scan.upgrade().is_some() && old_report.upgrade().is_some());
    drop(added);
    assert!(old_scan.upgrade().is_none());
    assert!(old_report.upgrade().is_none());
    assert!(
        result.snapshot.report().registered_folders[0]
            .setups
            .is_empty()
    );
    let handed = core.window.handed();
    assert!(
        handed.as_ref().expect("report").report.registered_folders[0]
            .setups
            .is_empty()
    );
}
