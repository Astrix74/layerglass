//! Paths requested by readers. These `Builder` methods record each request. At the end of the scan,
//! `watch.rs` resolves the real paths and removes duplicates.

use std::path::{Path, PathBuf};

use super::{Builder, WatchPath};
use crate::PreviewDirectory;
use crate::fs::paths;

impl Builder<'_> {
    /// Watches an entire directory tree, such as `skills`, where new files may appear at any time.
    pub(crate) fn watch_tree(&mut self, path: PathBuf) {
        self.watch.push(WatchPath {
            pinned: false,
            path,
            tree: true,
            only: Vec::new(),
            exact: Vec::new(),
        });
    }

    /// Watches only for these names to appear or change in a directory with other contents. A
    /// leading `*` matches a suffix and a trailing one matches a prefix.
    pub(crate) fn watch_names(&mut self, path: PathBuf, only: &[&'static str]) {
        self.watch.push(WatchPath {
            pinned: false,
            path,
            tree: false,
            only: only.to_vec(),
            exact: Vec::new(),
        });
    }

    /// Watches a file outside the report separately, such as a shell file.
    pub(crate) fn watch_file(&mut self, path: PathBuf) {
        self.watch.push(WatchPath {
            pinned: false,
            path,
            tree: false,
            only: Vec::new(),
            exact: Vec::new(),
        });
    }

    /// Watches the file itself, following links to their targets. Also watches the original name in
    /// its parent so missing markers and Git pointers can appear or links can change targets. Skip
    /// the parent watch for the home folder and its ancestors.
    pub(crate) fn watch_named_file(&mut self, path: PathBuf) {
        if let (Some(folder), Some(name)) = (path.parent(), path.file_name())
            && !self.roots.home.starts_with(folder)
        {
            self.watch.push(WatchPath {
                pinned: false,
                path: folder.to_path_buf(),
                tree: false,
                only: Vec::new(),
                exact: vec![name.to_os_string()],
            });
        }
        self.watch_file(path);
    }

    /// Watches for a required reference to reappear. If trailing directories don't exist yet,
    /// watches the next name in the nearest verified parent.
    pub(crate) fn watch_reference(&mut self, path: &Path) {
        self.watch_entry(path);
        self.watch_links(path);
    }

    /// Watches each link itself along the path. Retargeting a directory link may leave the old
    /// target and all files under it unchanged.
    pub(crate) fn watch_links(&mut self, path: &Path) {
        if let Ok((target, ..)) = paths::follow_recording_links(
            path,
            &mut crate::fs::read_scope::Entries::default(),
            |link| self.watch_entry(link),
        ) && target != path
        {
            // If the final target temporarily disappears, the link stays in place. Watch the real
            // parent directory for the target to reappear.
            self.watch_entry(&target);
        }
    }

    /// Registers only the directory entry that changes, without recursively resolving the link
    /// being registered.
    pub(crate) fn watch_entry(&mut self, path: &Path) {
        let mut next = path;
        while let Some(parent) = next
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            if self.roots.home.starts_with(parent) && self.roots.home != parent {
                break;
            }
            if paths::real_dir(parent).is_some() {
                if let Some(name) = next.file_name() {
                    self.watch.push(WatchPath {
                        pinned: false,
                        path: parent.to_path_buf(),
                        tree: false,
                        only: Vec::new(),
                        exact: vec![name.to_os_string()],
                    });
                }
                break;
            }
            next = parent;
        }
    }

    /// Watches both the real project directory and the name the user selected in the picker. A
    /// retargeted symbolic link or replacement under the same name requires a fresh identity check.
    pub(crate) fn watch_project(&mut self, project: &PreviewDirectory) {
        let (selected, real) = project.places();
        self.watch_reference(real);
        if selected != real {
            self.watch_links(selected);
        }
    }

    /// Restricts watches added in `register` to their paths at registration time. If a directory is
    /// later replaced by a link, the watch won't follow it outside the authorized scope.
    pub(crate) fn watch_pinned(&mut self, register: impl FnOnce(&mut Self)) {
        let first = self.watch.len();
        register(self);
        for watch in &mut self.watch[first..] {
            watch.pinned = true;
        }
    }
}
