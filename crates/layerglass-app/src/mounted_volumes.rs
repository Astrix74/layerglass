//! The app API passes the system mount table to the core at the start of each read. The callback
//! takes no path, so Swift needn't know which file is opening. The app uses getfsstat(MNT_NOWAIT)
//! and tests supply an in-memory table. `Machine` stores the callback for background refreshes to
//! use as well.

use layerglass_core::{MountedVolume, ReadScope};

use crate::Snapshot;

/// Supplies the complete system mount table through a native adapter. Returns `None` on failure so
/// the core stops the current disk read.
#[uniffi::export(with_foreign)]
pub trait MountedVolumes: Send + Sync {
    /// Returns all mount entries currently cached by the kernel. Includes remote and nonbrowsable
    /// volumes so their local parent volumes aren't used by mistake.
    fn volumes(&self) -> Option<Vec<MountedVolume>>;
}

impl Snapshot {
    /// Handles ordinary name queries entirely in memory. Temporary projects require a fresh check
    /// of the volume table and directory identity.
    pub(super) fn current_access(&self) -> bool {
        if !self.active() {
            return false;
        }
        if !self.scan.has_preview() {
            return true;
        }
        let _scope = self.read_scope();
        self.scan.access_current()
    }

    /// The snapshot pins the ID table, but file reads still require a current mount check. Every
    /// request to open a file, search, or reveal a secret starts here.
    pub(crate) fn read_scope(&self) -> ReadScope {
        ReadScope::start_with(|| self.volumes.volumes())
    }
}
