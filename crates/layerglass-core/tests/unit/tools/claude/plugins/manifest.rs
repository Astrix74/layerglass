use super::inside;
use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};

#[test]
fn a_component_path_stays_inside_the_plugin() {
    let temp = tempfile::tempdir().expect("temporary plugin");
    let root = temp.path().join("p/x");
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    assert_eq!(inside(&root, "./a/b.md"), Some(root.join("a/b.md")));
    assert_eq!(inside(&root, "."), Some(root.clone()));
    assert_eq!(inside(&root, "../y"), None);
    assert_eq!(inside(&root, "./a/../../y"), None);
    assert_eq!(inside(&root, "a/b.md"), None);
    assert_eq!(inside(&root, "/etc/passwd"), None);
    assert_eq!(inside(&root, "./a\\b.md"), None);
}
