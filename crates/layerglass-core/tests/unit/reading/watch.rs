//! Tests watch list deduplication here to control source file order directly. A hash table
//! determines the order in the public interface.

#![allow(clippy::disallowed_methods)] // Tests write only in temporary directories.

use super::{WatchPath, watch_paths};
use crate::{LOCAL_VOLUME_FLAG, MountedVolume, ReadScope};

/// The same files produce the same watch list regardless of source order. Each file is registered
/// twice, first by the adapter under the directory access grant and again as a source after
/// reading. The list exceeds the standard library's short-list sorting threshold so identical paths
/// can actually change places.
#[test]
fn the_same_files_give_the_same_list_in_any_order() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let files: Vec<_> = (0..64)
        .map(|n| {
            let path = folder.join(format!("{n:02}.json"));
            std::fs::write(&path, "{}").unwrap();
            path
        })
        .collect();
    let _scope = ReadScope::new(Some(vec![MountedVolume {
        path: b"/".to_vec(),
        flags: LOCAL_VOLUME_FLAG,
    }]));
    let wanted: Vec<_> = files
        .iter()
        .map(|path| WatchPath {
            path: path.clone(),
            pinned: true,
            tree: false,
            only: Vec::new(),
            exact: Vec::new(),
        })
        .collect();
    let list = |first: usize| {
        let read = files.iter().cycle().skip(first).take(files.len());
        watch_paths(&wanted, read.map(|path| (path.as_path(), None)))
    };
    let expected = list(0);
    assert_eq!(expected.len(), files.len());
    for first in 1..files.len() {
        assert_eq!(list(first), expected);
    }
}
