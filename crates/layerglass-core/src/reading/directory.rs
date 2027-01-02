//! Each scan retains verified resource directories. Readers register roots for skills, plugins, and
//! memory. `Scan` expands them one level at a time by ID (`scan/directory.rs`) and accepts no
//! arbitrary paths.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::fs::read_scope::FileType;

use crate::sources::text::FileStamp;
use crate::{fs::disk, fs::paths, fs::read_scope, model::ids, sources::text};

/// Directory entries the snapshot retains on demand. Stores only checked paths, metadata, and names
/// in the current directory. File contents stay out of the snapshot registry.
#[derive(Default)]
pub(crate) struct DirectoryRegistry {
    /// Two links can lead to the same directory. Each keeps its own display path and ancestors.
    folders: Mutex<HashMap<String, Arc<Directory>>>,
    /// Regular files found in directories the user actually expanded.
    files: Mutex<HashMap<String, (PathBuf, FileStamp, bool)>>,
    /// Verified masking context for large text files. Stores only byte offsets.
    prefixes: Mutex<HashMap<String, Arc<Mutex<text::PlainPrefix>>>>,
}

/// A directory entry. Sorting waits until the first open. If the directory changes, outstanding
/// page requests must use the next snapshot.
pub(crate) struct Directory {
    /// The path shown to the user, preserving links.
    pub(crate) path: PathBuf,
    /// The same setup and access scope as the source. Unscoped resources follow ordinary file ID
    /// and read rules.
    pub(crate) scope: Option<String>,
    /// The real root this resource directory is authorized to read.
    pub(crate) root: PathBuf,
    /// Ancestors on this branch only, excluding branches reached through other aliases.
    pub(crate) ancestors: Vec<PathBuf>,
    /// The directory's identity and modification time at registration.
    pub(crate) stamp: FileStamp,
    /// Names in the directory. Listing them doesn't read subdirectories or open child files.
    pub(crate) names: OnceLock<Result<Vec<OsString>, io::ErrorKind>>,
}

/// Includes the current access scope in directory and member IDs. Ordinary resources keep their
/// path-based IDs.
fn resource_id(kind: char, root: &Path, path: &Path, scope: Option<&str>) -> String {
    let root = root.to_string_lossy();
    let path = path.to_string_lossy();
    match scope {
        Some(scope) => ids::id(kind, &[&root, &path, scope]),
        None => ids::id(kind, &[&root, &path]),
    }
}

impl Directory {
    /// Registers only the first version of each entry in a snapshot. Adds the version to IDs passed
    /// to the window so it can detect changes in later scans.
    fn versioned_id(&self, key: &str) -> String {
        let version = ids::id('v', &[&self.stamp.page_version()]);
        format!("{key}.{version}")
    }

    /// Checks members against the same resource root and access scope when expanding a directory or
    /// restoring the user's place.
    pub(crate) fn member_id(&self, path: &Path) -> String {
        resource_id('b', &self.root, path, self.scope.as_deref())
    }

    /// Checks the version against the same open directory handle for paging and restoring the
    /// user's place.
    pub(crate) fn checked_handle(&self) -> std::io::Result<Option<std::fs::File>> {
        let (kind, stamp, handle) = open_inspected(&self.path).map_err(|_| read_scope::denied())?;
        Ok((kind == FileType::Directory && stamp == self.stamp).then_some(handle))
    }

    /// Excludes credentials files from directory listings. Checks filenames for sources with
    /// additional restrictions. Private directory names can still appear.
    pub(crate) fn hidden_file(&self, path: &Path) -> bool {
        text::sensitive(path)
            || self.scope.is_some()
                && path
                    .file_name()
                    .is_some_and(|name| crate::sources::private_path(Path::new(name)))
    }

    /// Allows only members that pass the source's permission checks to expand or open.
    pub(crate) fn permits(&self, path: &Path, stamp: &FileStamp, kind: FileType) -> bool {
        let Ok(relative) = path.strip_prefix(&self.path) else {
            return false;
        };
        let Ok(real) = stamp.real.strip_prefix(&self.root) else {
            return false;
        };
        if text::private_resource(relative)
            || text::private_resource(real)
            || text::sensitive(path)
            || text::sensitive(&stamp.real)
        {
            return false;
        }
        if self.scope.is_some() {
            !crate::sources::private_path(relative)
                && !crate::sources::private_path(real)
                && (kind != FileType::RegularFile || crate::sources::single_link(stamp).is_ok())
        } else {
            true
        }
    }
}

/// Reads the file type, identity, and modification time from the same descriptor so later
/// operations can reject replaced objects.
pub(crate) fn inspect(path: &Path) -> Result<(FileType, FileStamp), paths::Unreachable> {
    open_inspected(path).map(|(kind, stamp, _)| (kind, stamp))
}

/// Keeps the inspected handle so the preview can come directly from the same directory after root
/// registration without resolving the path again.
pub(crate) fn open_inspected(
    path: &Path,
) -> Result<(FileType, FileStamp, std::fs::File), paths::Unreachable> {
    use paths::Unreachable::Unavailable;
    let _fresh = disk::Remembering::pause();
    let mut entries = read_scope::Entries::default();
    let (real, exists, _) = paths::follow_with(&paths::normalize(path), &mut entries)?;
    if !exists {
        return Err(Unavailable);
    }
    let stat = entries.endpoint(&real).map_err(|_| Unavailable)?;
    let kind = read_scope::kind(&stat);
    if !matches!(kind, FileType::RegularFile | FileType::Directory) {
        return Err(Unavailable);
    }
    let handle = entries.open(&real, kind).map_err(|_| Unavailable)?;
    Ok((
        kind,
        FileStamp::from_file(real, &handle).map_err(|_| Unavailable)?,
        handle,
    ))
}

/// Holds a resource directory open during registration. The snapshot keeps the directory's paths,
/// access scope, and version after enumeration closes the handle.
pub(crate) struct OpenedRoot {
    /// The directory access ID tied to this snapshot.
    pub(crate) id: String,
    /// The real root after mount, link, and type checks.
    pub(crate) real: PathBuf,
    /// The read-only handle shared by the entry file and the directory preview.
    pub(crate) handle: std::fs::File,
    /// Whether opening the directory registered a new root. The root can be withdrawn only if it
    /// was newly registered and this result is discarded.
    pub(super) added: bool,
}

impl DirectoryRegistry {
    /// Reuses only registered roots. Authorization for subdirectories, paging, on-demand file IDs,
    /// and masking context for the original text doesn't carry across snapshots.
    pub(crate) fn roots_only(&self) -> Self {
        let roots = self
            .folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, folder)| folder.ancestors.len() == 1)
            .map(|(id, folder)| (id.clone(), Arc::clone(folder)))
            .collect();
        Self {
            folders: Mutex::new(roots),
            ..Self::default()
        }
    }

    /// Registers a browsable root for a skill, plugin, or memory directory verified during the
    /// scan. Returns its ID, real location, and a handle just for this enumeration. The snapshot
    /// doesn't keep the handle open.
    pub(crate) fn open_root(&self, path: &Path, scope: Option<&str>) -> Option<OpenedRoot> {
        let (kind, stamp, handle) = open_inspected(path).ok()?;
        if kind != FileType::Directory || text::sensitive(path) || text::sensitive(&stamp.real) {
            return None;
        }
        let real = stamp.real.clone();
        let (id, added) = self.add_directory(path, &real, &[], stamp, scope);
        Some(OpenedRoot {
            id,
            real,
            handle,
            added,
        })
    }

    /// Withdraws only directories newly registered during snapshot construction and still awaiting
    /// delivery.
    pub(super) fn discard_root(&mut self, id: &str) {
        if let Some((key, _)) = id.split_once('.') {
            self.folders
                .get_mut()
                .unwrap_or_else(|e| e.into_inner())
                .remove(key);
        }
    }

    /// Checks that the original path, real directory, and version still match when the entry point
    /// needs separate resolution or the resource preview finishes. Checks the disk outside the
    /// lock.
    pub(crate) fn current_root(&self, id: &str) -> bool {
        self.folder(id).is_some_and(|root| {
            root.stamp.matches_path(&root.path, || {
                let (kind, stamp) = inspect(&root.path).ok()?;
                (kind == FileType::Directory).then_some(stamp)
            })
        })
    }

    /// Registers a path as written in this snapshot. Entries with the same name under different
    /// roots can't share authorization.
    pub(crate) fn add_directory(
        &self,
        path: &Path,
        root: &Path,
        ancestors: &[PathBuf],
        stamp: FileStamp,
        scope: Option<&str>,
    ) -> (String, bool) {
        let key = resource_id('d', root, path, scope);
        let mut folders = self.folders.lock().unwrap_or_else(|e| e.into_inner());
        let mut added = false;
        let folder = folders.entry(key.clone()).or_insert_with(|| {
            added = true;
            let mut chain = ancestors.to_vec();
            chain.push(stamp.real.clone());
            Arc::new(Directory {
                path: path.to_owned(),
                root: root.to_owned(),
                scope: scope.map(str::to_owned),
                ancestors: chain,
                stamp,
                names: OnceLock::new(),
            })
        });
        (folder.versioned_id(&key), added)
    }

    /// Restores a previously selected member only if the entry point, real root, and access scope
    /// still match. The current snapshot rechecks the version.
    pub(crate) fn selected_root(&self, id: &str) -> Option<Arc<Directory>> {
        let (key, _) = id.split_once('.')?;
        self.folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .filter(|folder| folder.ancestors.len() == 1)
            .cloned()
    }

    /// Accepts only IDs that exactly match the registered version for the directory page.
    pub(crate) fn folder(&self, id: &str) -> Option<Arc<Directory>> {
        let (key, _) = id.split_once('.')?;
        self.folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .filter(|folder| folder.versioned_id(key) == id)
            .cloned()
    }

    /// Returns a regular file found while expanding a directory, including its entry path, version
    /// at discovery, and whether hard links need rechecking.
    pub(crate) fn file(&self, id: &str) -> Option<(PathBuf, FileStamp, bool)> {
        self.files
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// Records a regular file found while expanding a directory. Keeps the original version for
    /// files already recorded so the ID the user sees always refers to the same file.
    pub(crate) fn remember_file(&self, id: String, path: PathBuf, stamp: FileStamp, scoped: bool) {
        self.files
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id)
            .or_insert((path, stamp, scoped));
    }

    /// Returns the verified masking context shared across pages of a large file.
    pub(crate) fn prefix(&self, id: &str) -> Arc<Mutex<text::PlainPrefix>> {
        self.prefixes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id.to_owned())
            .or_default()
            .clone()
    }
}
