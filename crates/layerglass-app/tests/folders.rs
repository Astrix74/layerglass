//! Checks registration through the system picker, persistence, rereading, and removal of a
//! configuration directory. Verifies that the original directory remains in place.

mod test_mac;

use std::fs;

use layerglass_app::LayerglassError;
use layerglass_core::model::{Report, SetupHow, ShownSetup, ToolId};
use test_mac::Mac;

/// Creates the default Claude Code directory and a separate directory with its own Claude Code
/// settings.
fn mac_with_another_folder() -> Mac {
    let mac = Mac::new();
    mac.home(".claude/settings.json", r#"{ "model": "opus" }"#);
    mac.home("orca/home/settings.json", r#"{ "model": "sonnet" }"#);
    mac
}

/// Returns the ID and discovery method of every setup for the first tool.
fn setups(report: &Report) -> Vec<(String, SetupHow)> {
    report.tools[0]
        .setups
        .iter()
        .map(|s| (s.id.clone(), s.how.clone()))
        .collect()
}

fn path(mac: &Mac, rel: &str) -> String {
    mac.path(rel).to_string_lossy().into_owned()
}

#[test]
fn a_folder_with_a_tools_files_is_added_kept_and_read_after_a_restart() {
    let mac = mac_with_another_folder();
    let core = mac.core();
    core.scan().unwrap();
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    let found = setups(&added.snapshot.report());
    assert_eq!(found.len(), 2);
    assert!(found.contains(&(added.setup.clone().expect("setup"), SetupHow::Added)));
    // The app saves the registration list in its data directory so it can read it on the next
    // launch.
    assert!(mac.data.join("added-folders.json").is_file());
    let again = mac.core().scan().unwrap().report();
    assert_eq!(setups(&again).len(), 2);
}

#[test]
fn a_folder_that_is_already_a_setup_just_opens() {
    let mac = mac_with_another_folder();
    let core = mac.core();
    let report = core.scan().unwrap().report();
    let default = setups(&report)[0].0.clone();
    let opened = core.add_folder(path(&mac, ".claude")).expect("opened");
    assert_eq!(opened.setup, Some(default));
    assert!(
        !mac.data.join("added-folders.json").exists(),
        "nothing kept"
    );
}

#[test]
fn a_folder_without_any_tools_files_is_refused() {
    let mac = mac_with_another_folder();
    fs::create_dir_all(mac.path("photos")).expect("folder");
    let core = mac.core();
    core.scan().unwrap();
    assert!(matches!(
        core.add_folder(path(&mac, "photos")),
        Err(LayerglassError::NotToolFolder)
    ));
    assert!(matches!(
        core.add_folder("orca/home".to_owned()),
        Err(LayerglassError::NotToolFolder)
    ));
    assert!(!mac.data.join("added-folders.json").exists());
}

#[test]
fn removing_an_added_folder_forgets_it_and_leaves_the_folder_alone() {
    let mac = mac_with_another_folder();
    let core = mac.core();
    core.scan().unwrap();
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    let report = core
        .remove_folder(added.snapshot.report().registered_folders[0].id.clone())
        .expect("removed")
        .report();
    assert_eq!(setups(&report).len(), 1);
    assert!(mac.path("orca/home/settings.json").is_file());
    // The default configuration directory is independent of directories the user registers
    // separately.
    let default = setups(&report)[0].0.clone();
    assert!(matches!(
        core.remove_folder(default),
        Err(LayerglassError::NotAddedFolder { .. })
    ));
}

#[test]
fn a_broken_list_counts_as_empty() {
    let mac = mac_with_another_folder();
    fs::create_dir_all(&mac.data).expect("data folder");
    fs::write(mac.data.join("added-folders.json"), "not json").expect("broken list");
    let report = mac.core().scan().unwrap().report();
    assert_eq!(setups(&report).len(), 1);
}

#[test]
fn saving_a_list_keeps_existing_permissions_and_does_not_reuse_an_old_staging_file() {
    use std::os::unix::fs::PermissionsExt as _;

    let mac = mac_with_another_folder();
    fs::create_dir_all(&mac.data).unwrap();
    let list = mac.data.join("added-folders.json");
    fs::write(&list, "[]").unwrap();
    fs::set_permissions(&list, fs::Permissions::from_mode(0o660)).unwrap();
    let old_stage = mac.data.join("added-folders.json.next");
    fs::write(&old_stage, "previous temporary content").unwrap();
    let core = mac.core();
    core.scan().unwrap();
    core.add_folder(path(&mac, "orca/home")).expect("added");
    assert_eq!(
        fs::metadata(list).unwrap().permissions().mode() & 0o777,
        0o660
    );
    assert_eq!(
        fs::read_to_string(old_stage).unwrap(),
        "previous temporary content"
    );
}

#[test]
fn a_broken_list_is_set_aside_before_the_next_change_saves_over_it() {
    let mac = mac_with_another_folder();
    fs::create_dir_all(&mac.data).expect("data folder");
    let list = mac.data.join("added-folders.json");
    let aside = mac.data.join("added-folders.json.unreadable");
    let broken = r#"{ "not": "a list" }"#;
    fs::write(&aside, "an older broken list").expect("older copy");
    fs::write(&list, broken).expect("broken list");
    let core = mac.core();
    core.scan().unwrap();
    assert_eq!(
        fs::read_to_string(&list).expect("list"),
        broken,
        "reading moves nothing"
    );
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    // The current corrupt list replaces the old copy set aside. The new registration list should
    // include the directory just selected.
    assert_eq!(fs::read_to_string(&aside).expect("set aside"), broken);
    assert_eq!(setups(&added.snapshot.report()).len(), 2);
    assert_eq!(setups(&mac.core().scan().unwrap().report()).len(), 2);
}

#[test]
fn the_report_a_folder_change_returns_is_what_update_compares_with() {
    let mac = mac_with_another_folder();
    let core = mac.core();
    let report = core.scan().unwrap().report();
    let shown = vec![ShownSetup {
        tool: ToolId::ClaudeCode,
        setup: setups(&report)[0].0.clone(),
    }];
    let quiet = |core: &layerglass_app::Core| {
        let change = core.update(shown.clone()).expect("updated").change;
        assert!(
            change.flash.is_empty() && change.named.is_empty(),
            "{change:?}"
        );
    };
    // The report returned when adding a directory already includes this edit. The next refresh
    // shouldn't announce it again.
    mac.home(".claude/settings.json", r#"{ "model": "haiku" }"#);
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    quiet(&core);
    mac.home(".claude/settings.json", r#"{ "model": "sonnet" }"#);
    core.remove_folder(added.snapshot.report().registered_folders[0].id.clone())
        .expect("removed");
    quiet(&core);
}

#[test]
fn a_registered_folder_stays_removable_after_its_directory_disappears() {
    let mac = mac_with_another_folder();
    let core = mac.core();
    core.scan().unwrap();
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    let registration = added.snapshot.report().registered_folders[0].id.clone();
    fs::remove_dir_all(mac.path("orca/home")).expect("remove fixture directory");

    let report = core.scan().unwrap().report();
    assert_eq!(report.registered_folders.len(), 1);
    let folder = &report.registered_folders[0];
    assert_eq!(folder.id, registration);
    assert_eq!(folder.path, "~/orca/home");
    assert!(folder.setups.is_empty());
    assert_eq!(setups(&report).len(), 1);

    let report = core
        .remove_folder(registration)
        .expect("remove registration")
        .report();
    assert!(report.registered_folders.is_empty());
    assert!(
        mac.core()
            .scan()
            .unwrap()
            .report()
            .registered_folders
            .is_empty()
    );
}

#[test]
fn old_duplicate_registrations_are_listed_once_and_removed_together() {
    let mac = mac_with_another_folder();
    fs::create_dir_all(&mac.data).expect("data folder");
    let folder = path(&mac, "missing");
    let list = serde_json::to_string(&[&folder, &folder]).expect("json");
    fs::write(mac.data.join("added-folders.json"), list).expect("saved old list");
    let core = mac.core();
    let report = core.scan().unwrap().report();
    assert_eq!(report.registered_folders.len(), 1);
    assert!(report.registered_folders[0].setups.is_empty());
    let report = core
        .remove_folder(report.registered_folders[0].id.clone())
        .expect("remove")
        .report();
    assert!(report.registered_folders.is_empty());
}

#[test]
fn one_registration_keeps_both_tools_and_recovers_when_files_return() {
    let mac = mac_with_another_folder();
    mac.home("orca/home/config.toml", "model = 'test'\n");
    let core = mac.core();
    core.scan().unwrap();
    let added = core.add_folder(path(&mac, "orca/home")).expect("added");
    let registration = &added.snapshot.report().registered_folders[0];
    assert_eq!(registration.setups.len(), 2);
    assert!(
        registration
            .setups
            .contains(added.setup.as_ref().expect("setup"))
    );
    fs::remove_dir_all(mac.path("orca/home")).expect("remove fixture directory");
    assert!(
        core.scan().unwrap().report().registered_folders[0]
            .setups
            .is_empty()
    );
    mac.home("orca/home/config.toml", "model = 'returned'\n");
    let restored = core.scan().unwrap().report();
    assert_eq!(restored.registered_folders[0].id, registration.id);
    assert_eq!(restored.registered_folders[0].setups.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_broken_registered_symlink_is_removed_by_its_original_registration() {
    let mac = mac_with_another_folder();
    std::os::unix::fs::symlink(mac.path("orca/home"), mac.path("alias")).expect("fixture symlink");
    let core = mac.core();
    core.scan().unwrap();
    let added = core.add_folder(path(&mac, "alias")).expect("added");
    let registration = added.snapshot.report().registered_folders[0].id.clone();
    fs::remove_dir_all(mac.path("orca/home")).expect("remove fixture target");
    core.scan().unwrap();
    let report = core.remove_folder(registration).expect("remove").report();
    assert!(report.registered_folders.is_empty());
    assert!(
        fs::symlink_metadata(mac.path("alias"))
            .expect("symlink retained")
            .is_symlink()
    );
}

#[test]
fn selecting_a_removed_folder_in_an_outdated_window_registers_it_again() {
    let mac = mac_with_another_folder();
    let first = mac.core();
    first.scan().unwrap();
    let folder = path(&mac, "orca/home");
    let added = first.add_folder(folder.clone()).unwrap();
    let registration = added.snapshot.report().registered_folders[0].id.clone();
    let second = mac.core();
    second.scan().unwrap();
    first.remove_folder(registration.clone()).unwrap();
    assert!(matches!(
        second.remove_folder(registration.clone()),
        Err(LayerglassError::NotAddedFolder { .. })
    ));
    let reopened = second.add_folder(folder).unwrap();
    assert_eq!(reopened.setup, added.setup);
    let saved = mac.core().scan().unwrap().report();
    assert_eq!(saved.registered_folders.len(), 1);
    assert_eq!(saved.registered_folders[0].id, registration);
}

#[test]
fn removing_a_registration_invalidates_files_when_each_window_refreshes() {
    let mac = mac_with_another_folder();
    let first = mac.core();
    first.scan().unwrap();
    let added = first.add_folder(path(&mac, "orca/home")).unwrap();
    let second = mac.core();
    let other = second.scan().unwrap();
    let report = added.snapshot.report();
    let file = report
        .files
        .iter()
        .find(|f| f.path.ends_with("orca/home/settings.json"))
        .unwrap();
    assert!(other.read_file(file.id.clone(), None).is_ok());
    first
        .remove_folder(report.registered_folders[0].id.clone())
        .unwrap();
    assert!(added.snapshot.read_file(file.id.clone(), None).is_err());
    assert!(
        second
            .scan()
            .unwrap()
            .report()
            .registered_folders
            .is_empty()
    );
    assert!(other.read_file(file.id.clone(), None).is_err());
}

#[test]
fn separate_windows_keep_both_simultaneous_folder_registrations() {
    let mac = Mac::new();
    let mut threads = Vec::new();
    let ready = std::sync::Arc::new(std::sync::Barrier::new(2));
    for name in ["one", "two"] {
        mac.home(&format!("{name}/opencode.json"), "{}");
        let core = mac.core();
        core.scan().unwrap();
        let barrier = ready.clone();
        let path = mac.path(name);
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            core.add_folder(path.display().to_string()).unwrap()
        }));
    }
    for thread in threads {
        thread.join().unwrap();
    }
    let report = mac.core().scan().unwrap().report();
    assert_eq!(report.registered_folders.len(), 2);
    assert!(
        report
            .registered_folders
            .iter()
            .all(|folder| folder.setups.len() == 1)
    );
}
