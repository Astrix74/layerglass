//! Checks that Settings shows an empty list only when the registration list is truly absent.

use super::*;

#[test]
fn only_a_missing_folder_list_reads_as_empty() {
    let base = tempfile::tempdir().unwrap();
    let base = base.path().canonicalize().unwrap();
    let folder = base.join(crate::APP_SUPPORT).join(crate::APP_ID);
    let _scope = layerglass_core::ReadScope::start_with(|| {
        Some(vec![layerglass_core::MountedVolume {
            path: b"/".to_vec(),
            flags: layerglass_core::LOCAL_VOLUME_FLAG,
        }])
    });
    let read = || read_checked::<Vec<String>>(&folder, "added-folders.json");
    assert!(read().unwrap().is_none());
    std::fs::create_dir_all(&folder).unwrap();
    assert!(read().unwrap().is_none());
    std::fs::write(folder.join("added-folders.json"), "[]").unwrap();
    assert!(read().unwrap().is_some());
    std::fs::write(folder.join("added-folders.json"), "{").unwrap();
    assert!(read().is_err());
    assert_eq!(
        std::fs::read_to_string(folder.join("added-folders.json")).unwrap(),
        "{"
    );
    std::fs::remove_file(folder.join("added-folders.json")).unwrap();
    std::fs::write(folder.join("added-folders.json.unreadable"), "{").unwrap();
    assert!(read().is_err());
}
