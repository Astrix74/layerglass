//! Checks temporary project access. `checked_read` withholds file and directory contents if access
//! is revoked or the directory is replaced.

use super::Scan;
use crate::PreviewDirectory;
use crate::model::ToolInstallation;
use crate::sources::PreviewAccess;

impl Scan {
    /// Shares the authorization check across read entry points. Rejects directories with revoked
    /// access even when the caller uses the Rust scan directly.
    pub(super) fn checked_read<T>(
        &self,
        id: &str,
        read: impl FnOnce() -> Result<T, crate::Error>,
    ) -> Result<T, crate::Error> {
        if !self.access_current() {
            return Err(crate::Error::UnknownFile(id.to_owned()));
        }
        let result = read()?;
        if !self.access_current() {
            return Err(crate::Error::UnknownFile(id.to_owned()));
        }
        Ok(result)
    }

    /// Supplies the tool picker with evidence from the same check as the report.
    pub fn installations(&self) -> &[ToolInstallation] {
        &self.index.installations
    }

    /// Finds the active preview in the same project list as ordinary projects, with the tools that
    /// participate in it.
    pub fn preview_row(&self) -> Option<crate::model::ProjectRow> {
        let access = self.index.preview.as_ref()?;
        if !self.access_active() {
            return None;
        }
        let id = access.project_id();
        crate::rules::project_rows(self.report(), &[])
            .into_iter()
            .find(|row| row.preview && row.id == id)
    }

    /// Checks that the user can still open and end this temporary view from the actual project list
    /// when the window accepts a folder selection or refresh. Selecting the same path again creates
    /// a new operation ID, so an old scan can't resume under the new grant. Requires the current
    /// volume check to be in scope.
    pub fn can_present_preview(&self, directory: &PreviewDirectory) -> bool {
        if self.preview_generation() != Some(directory.generation()) {
            return false;
        }
        let id = directory.id();
        (self.preview_row().is_some()
            || crate::rules::project_rows(self.report(), &[])
                .iter()
                .any(|row| row.preview && row.id == id))
            && directory.is_current()
    }

    /// Returns only the original picker operation ID carried by the snapshot. After revocation, the
    /// shared access check rejects old queries.
    pub fn preview_generation(&self) -> Option<u64> {
        self.index.preview.as_ref().map(PreviewAccess::generation)
    }

    /// Checks whether the snapshot contains a temporary directory. Only these snapshots need a
    /// current volume table for name searches.
    pub fn has_preview(&self) -> bool {
        self.index.preview.is_some()
    }

    /// Checks only for revoked access in tight loops to avoid reopening the directory for every
    /// match.
    pub fn access_active(&self) -> bool {
        self.index
            .preview
            .as_ref()
            .is_none_or(PreviewAccess::active)
    }

    /// Verifies both directory identity and authorization before and after disk access to reject
    /// late results from older tasks.
    pub fn access_current(&self) -> bool {
        self.index
            .preview
            .as_ref()
            .is_none_or(PreviewAccess::current)
    }
}
