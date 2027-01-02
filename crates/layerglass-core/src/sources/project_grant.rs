//! The project directory selected in the system dialog. Access lasts only as long as the open
//! handle in memory. A rescan checks the selected entry, resolved target, and disk identity
//! together. The scan holds a `PreviewDirectory`. The snapshot holds only a `PreviewAccess`, which
//! can't extend the grant.
use crate::{Roots, local_path, open_local_directory, project_id, sources::text::FileStamp};
use std::{
    fs::File,
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// A process-wide, monotonically increasing ID for each selection. Even if the project path and
/// directory identity match, an old button can end only the original preview.
static NEXT_PREVIEW: AtomicU64 = AtomicU64::new(1);

/// A local project selection shared by macOS and Windows. Provides no operations to enumerate
/// directories or open arbitrary file contents.
#[derive(Clone)]
pub struct PreviewDirectory {
    /// The local path from the system dialog. Preserves the symbolic link entry for verification on
    /// refresh.
    selected: PathBuf,
    /// The ID assigned when the preview opens persists across rescans. It grants no read access.
    generation: u64,
    /// The real directory's stable location for deriving the project ID and matching records from
    /// the tool.
    real: PathBuf,
    /// Keeps the original directory handle open to prevent immediate reuse of a deleted object's
    /// ID.
    handle: Arc<File>,
    /// Copies of `PreviewDirectory` share this grant. Snapshot reads can't extend its lifetime.
    grant: Arc<()>,
    /// Any snapshot that detects an identity mismatch permanently revokes access. This flag holds
    /// neither the grant nor a file handle.
    revoked: Arc<AtomicBool>,
}

/// Compares directory identities only at the same depth to prevent case aliases from bypassing
/// restrictions on the home folder and its ancestors.
pub(crate) fn home_or_ancestor(home: &Path, candidate: &Path) -> bool {
    let depth = candidate.components().count();
    let Some(distance) = home.components().count().checked_sub(depth) else {
        return false;
    };
    let Some(ancestor) = home.ancestors().nth(distance) else {
        return false;
    };
    let identity = |path: &Path| {
        let handle = open_local_directory(path).ok()?;
        FileStamp::from_file(path.to_owned(), &handle)
            .ok()
            .map(|stamp| stamp.identity())
    };
    match (identity(candidate), identity(ancestor)) {
        (Some(a), Some(b)) => a == b,
        (None, _) => crate::fs::paths::real_file(candidate).is_none(),
        _ => true,
    }
}

impl PreviewDirectory {
    /// Synchronously revokes all copies of the grant when leaving configuration, including those
    /// held by scans still reading.
    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
    }

    /// Called only from the native directory picker callback. Rejects the home folder and its
    /// ancestors, relative paths, and volumes that can't be verified.
    pub fn open(selected: &Path, roots: &Roots) -> Option<Self> {
        if !selected.is_absolute() || selected.components().any(|c| c == Component::ParentDir) {
            return None;
        }
        let real = local_path(selected).ok()?;
        let home = local_path(&roots.home).ok()?;
        if real.parent().is_none() || home_or_ancestor(&home, &real) {
            return None;
        }
        let handle = Arc::new(open_local_directory(&real).ok()?);
        Some(Self {
            selected: selected.into(),
            generation: NEXT_PREVIEW
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .ok()?,
            real,
            handle,
            grant: Arc::new(()),
            revoked: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Works with the project ID to verify requests to end a preview. Selecting the same path again
    /// gives it a new ID.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Navigation uses only the project ID. The interface never receives the open handle.
    pub fn id(&self) -> String {
        project_id(&self.real)
    }

    /// Gives the snapshot weak references to the grant and directory handle. Even if a window
    /// retains the snapshot, access ends when the preview ends, another replaces it, or the user
    /// exits.
    pub(crate) fn access(&self) -> PreviewAccess {
        PreviewAccess {
            generation: self.generation,
            grant: Arc::downgrade(&self.grant),
            revoked: Arc::clone(&self.revoked),
            handle: Arc::downgrade(&self.handle),
            selected: self.selected.clone(),
            real: self.real.clone(),
        }
    }

    /// Gets the object's identity from the same file handle. Changes to directory contents preserve
    /// access. Redirecting a link or replacing the directory invalidates it.
    pub fn is_current(&self) -> bool {
        validate(&self.selected, &self.real, &self.handle, &self.revoked)
    }

    /// Scans accept only the current directory after rechecking it.
    pub(crate) fn current(&self) -> Option<PathBuf> {
        self.is_current().then(|| self.real.clone())
    }

    /// The selected entry and real directory, used to watch both names. Identical paths mean the
    /// entry passes through no links.
    pub(crate) fn places(&self) -> (&Path, &Path) {
        (&self.selected, &self.real)
    }
}

/// Older snapshots can only check the original grant. They hold no directory handle and can't grant
/// new access.
pub(crate) struct PreviewAccess {
    /// The entry returned by the system dialog.
    selected: PathBuf,
    /// The ID assigned when the preview opens persists across rescans. It grants no read access.
    generation: u64,
    /// The real directory at scan time.
    real: PathBuf,
    /// A weak reference to the handle for checking directory identity.
    handle: Weak<File>,
    /// A revocation indicator that's inexpensive to check during a query.
    grant: Weak<()>,
    /// Shares invalidation state with the picker and every scan under the same grant. Moving the
    /// original directory back can't restore access.
    revoked: Arc<AtomicBool>,
}

impl PreviewAccess {
    /// The ID assigned when the preview opens, identical to [`PreviewDirectory::generation`].
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The temporary project's ID in the report.
    pub(crate) fn project_id(&self) -> String {
        project_id(&self.real)
    }

    /// Checks whether the grant is active using only memory, without reopening the directory.
    pub(crate) fn active(&self) -> bool {
        self.grant.strong_count() > 0 && !self.revoked.load(Ordering::Acquire)
    }

    /// Checks the disk to confirm that the grant is active and the entry, real directory, and
    /// directory identity still match the original selection.
    pub(crate) fn current(&self) -> bool {
        self.active()
            && self
                .handle
                .upgrade()
                .is_some_and(|handle| validate(&self.selected, &self.real, &handle, &self.revoked))
            && self.active()
    }
}

/// Ends the grant at the first loss of directory identity. A successful check can't override
/// another thread's failure during validation.
fn validate(selected: &Path, expected: &Path, handle: &File, revoked: &AtomicBool) -> bool {
    if !revoked.load(Ordering::Acquire) && !matches_directory(selected, expected, handle) {
        revoked.store(true, Ordering::Release);
    }
    !revoked.load(Ordering::Acquire)
}

/// Checks the selected entry, resolved target, and the open file's device and object IDs together.
fn matches_directory(selected: &Path, expected: &Path, handle: &File) -> bool {
    let _fresh = crate::fs::disk::Remembering::pause();
    let Ok(real) = local_path(selected) else {
        return false;
    };
    if real != expected {
        return false;
    }
    let Ok(now) = open_local_directory(&real) else {
        return false;
    };
    let Ok(before) = FileStamp::from_file(real.clone(), handle) else {
        return false;
    };
    FileStamp::from_file(real, &now).is_ok_and(|after| before.same_object(&after))
}
