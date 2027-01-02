//! Accepts only local projects explicitly supplied by the system picker. Windows can't enumerate or
//! read files by path. The scan and subsequent refreshes recheck the device number and directory
//! identity and discard the temporary selection if the directory is replaced or becomes invalid.
use std::path::Path;
use std::sync::Arc;

use layerglass_core::PreviewDirectory;

use crate::reading::{Choice, Reading};
use crate::{Core, LayerglassError, Snapshot};

/// Ending a preview requires a match on both the project and the picker operation. The path alone
/// can't establish that the original authorization still applies.
#[derive(Clone, Debug, Eq, PartialEq, uniffi::Record)]
pub struct PreviewSession {
    /// The project ID after merging with tool records.
    pub project: String,
    /// Changes even when the same path is reopened. Comparisons are valid only within the current
    /// process.
    pub generation: u64,
}

/// Subsequent navigation uses only the project ID and the same snapshot.
#[derive(uniffi::Record)]
pub struct ProjectPreview {
    /// The project ID used for navigation.
    pub project: String,
    /// The full snapshot corresponding to the project ID.
    pub snapshot: Arc<Snapshot>,
}

impl Core {
    /// Keeps the previous selection if replacing it fails and it's still valid. If the original
    /// directory is also invalid, immediately revokes the old snapshot and publishes a regular
    /// scan. The caller already holds the turn for this reading and mustn't wait for it again.
    fn reject_preview(&self, reading: &Reading, project: String) -> LayerglassError {
        if !self.window.is_retired()
            && reading.latest().is_some_and(|scan| scan.has_preview())
            && reading.current_preview().is_none()
            && let Ok(next) =
                reading.scan(&self.machine.roots_now(), &reading.current_choice(), |_| {})
        {
            let _ = reading.publish(&next);
        }
        LayerglassError::UnknownProject { project }
    }
}

#[uniffi::export]
impl Core {
    /// Called only by the native directory picker. A temporary preview writes nothing to
    /// added-folders or the tool's trust records.
    pub fn preview_project(
        &self,
        selected_folder: String,
    ) -> Result<ProjectPreview, LayerglassError> {
        let _operation = self.operation();
        let reading = self.reading();
        let _turn = reading.turn();
        self.window.ensure_active()?;
        let _scope = self.machine.read_scope();
        self.window.ensure_active()?;
        let selected = PreviewDirectory::open(Path::new(&selected_folder), &self.machine.roots)
            .ok_or_else(|| self.reject_preview(&reading, String::new()))?;
        let project = selected.id();
        let choice = Choice {
            clients: reading.choice().clients.clone(),
            preview: Some(selected.clone()),
        };
        let candidate = reading.scan(&self.machine.roots_now(), &choice, |_| {})?;
        // Require an actual navigation row for the project. Finding the path during the scan alone
        // isn't enough to grant access.
        if !candidate.can_present_preview(&selected) {
            return Err(self.reject_preview(&reading, project));
        }
        self.adopt(&reading, choice, &candidate)?;
        Ok(ProjectPreview {
            project,
            snapshot: self.hand_latest()?,
        })
    }

    /// Revokes access only to the specified temporary project. A stale button can't close a
    /// different directory opened later.
    pub fn close_preview(&self, project: PreviewSession) -> Result<Arc<Snapshot>, LayerglassError> {
        let _operation = self.operation();
        let reading = self.reading();
        let _turn = reading.turn();
        self.window.ensure_active()?;
        let _scope = self.machine.read_scope();
        self.window.ensure_active()?;
        {
            let mut choice = reading.choice();
            if choice.preview.as_ref().is_none_or(|dir| {
                dir.generation() != project.generation || dir.id() != project.project
            }) {
                return Err(LayerglassError::UnknownProject {
                    project: project.project,
                });
            }
            // Revoke the weak grant before rebuilding independent records from the original tool.
            // Don't read through the old grant during the transition.
            if let Some(old) = choice.preview.take() {
                old.revoke();
            }
        }
        // Rejoin another window's reading if it shows the same configuration without a temporary
        // project.
        let choice = reading.current_choice();
        if !self.join(&reading, &choice)? {
            let next = reading.scan(&self.machine.roots_now(), &choice, |_| {})?;
            reading.publish(&next)?;
        }
        self.hand_latest()
    }
}
