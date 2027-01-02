//! Users add configuration folders through the system picker. Once the app confirms that the folder
//! contains settings for a tool, it saves the full path in the array in `added-folders.json`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use crate::{Core, LayerglassError, Snapshot, data_file};

/// The name of the list file in the app data folder.
const LIST_FILE: &str = "added-folders.json";

/// The `Core` instances in all windows share folder registrations. The lock covers only the
/// read-modify-write cycle and is released before rescanning.
static REGISTRATIONS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Reads only saved paths when the user expands the list of registered folders in Settings. Doesn't
/// probe directories or load tool configuration.
#[uniffi::export]
pub fn registered_paths(
    volumes: Arc<dyn crate::MountedVolumes>,
) -> Result<Vec<String>, LayerglassError> {
    let _scope = layerglass_core::ReadScope::start_with(|| volumes.volumes());
    Ok(data_file::read_checked(&crate::preferences::app_folder()?, LIST_FILE)?.unwrap_or_default())
}

/// The result of adding a folder, including the refreshed snapshot and the setup the UI should
/// open.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AddedFolder {
    /// The latest snapshot. Default and tool-specified setups reuse the previous scan.
    pub snapshot: Arc<Snapshot>,
    /// The setup ID for this directory in the snapshot. If files change while the folder is being
    /// added, there may be no setup to open. The registration remains in place.
    pub setup: Option<String>,
}

/// Reads the list on each scan of this Mac. Treats a missing, unreadable, or malformed file as an
/// empty list so other features keep working. Leaves the file in place. `data_folder` is the app
/// data folder.
pub(crate) fn load(data_folder: &Path) -> Vec<PathBuf> {
    data_file::read(data_folder, LIST_FILE)
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Before an edit, `data_file::read_to_change` moves a corrupt list aside so saving a new list
/// preserves the previous registrations. Returns `CantSave` if opening or moving the file fails.
fn load_to_change(data_folder: &Path) -> Result<Vec<PathBuf>, LayerglassError> {
    Ok(data_file::read_to_change(data_folder, LIST_FILE)?.unwrap_or_default())
}

/// Saves the list in the app data folder by writing a file alongside the original and renaming it
/// into place (`data_file::write`). Returns `CantSave` if the write fails.
fn save(data_folder: &Path, list: &[PathBuf]) -> Result<(), LayerglassError> {
    data_file::write(data_folder, LIST_FILE, list)
}

#[uniffi::export]
impl Core {
    /// Adds the folder the user chose in the system Open dialog, rescans, and returns the setup to
    /// open. `folder` is the full path. Default and tool-specified setups open directly. A manual
    /// registration is reused only while it remains on disk. Returns `NotToolFolder` if the folder
    /// contains no tool configuration. Swift skips this call if the user cancels and runs it off
    /// the main thread because it rescans.
    pub fn add_folder(&self, folder: String) -> Result<AddedFolder, LayerglassError> {
        // Serialize list changes so two folders added at once both get recorded.
        let _turn = self.operation();
        self.window.ensure_active()?;
        let _scope = self.machine.read_scope();
        let folder = PathBuf::from(folder);
        let last = self.last()?;
        let existing = last.setup_of_folder(&folder);
        // Open default directories and directories specified by the tool directly. Neither depends
        // on app registration.
        if let Some(id) = existing
            && last
                .report()
                .tools
                .iter()
                .flat_map(|tool| &tool.setups)
                .any(|setup| setup.id == id && setup.how != layerglass_core::model::SetupHow::Added)
        {
            return self.added_folder_result(&folder);
        }
        // A relative path is ambiguous. The Open dialog always supplies a full path.
        if !folder.is_absolute() || !layerglass_core::is_tool_folder(&folder) {
            return Err(LayerglassError::NotToolFolder);
        }
        let registrations = REGISTRATIONS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = load_to_change(&self.machine.data_folder)?;
        // Another window may just have removed a registration in this window's report. Reuse the
        // original entry only if it's still listed, even when the user selects another alias for
        // the same directory.
        let already_added = existing.is_some_and(|id| {
            last.report().registered_folders.iter().any(|entry| {
                entry.setups.iter().any(|setup| setup == id)
                    && last
                        .added_folder(&entry.id)
                        .is_some_and(|original| list.iter().any(|saved| saved == original))
            })
        });
        if !already_added && !list.contains(&folder) {
            list.push(folder.clone());
            self.window.ensure_active()?;
            save(&self.machine.data_folder, &list)?;
        }
        drop(registrations);
        self.read_again()?;
        self.added_folder_result(&folder)
    }

    /// Removes the saved entry for `registration` and returns a new snapshot. Works even when the
    /// directory is temporarily unavailable and leaves the folder itself intact. The ID must come
    /// from the report's folder registrations. Returns `NotAddedFolder` if the ID isn't found.
    pub fn remove_folder(&self, registration: String) -> Result<Arc<Snapshot>, LayerglassError> {
        let _turn = self.operation();
        self.window.ensure_active()?;
        let _scope = self.machine.read_scope();
        let scan = self.last()?;
        let Some(folder) = scan.added_folder(&registration) else {
            return Err(LayerglassError::NotAddedFolder { registration });
        };
        let registrations = REGISTRATIONS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = load_to_change(&self.machine.data_folder)?;
        // Don't let a stale ID in this window trigger another write for a registration another
        // window already removed.
        if !list.iter().any(|added| added == folder) {
            return Err(LayerglassError::NotAddedFolder { registration });
        }
        // Use the path saved at registration so removal still targets the right entry if the
        // directory or symbolic link is no longer valid.
        list.retain(|added| added != folder);
        self.window.ensure_active()?;
        save(&self.machine.data_folder, &list)?;
        drop(registrations);
        self.read_again()?;
        self.hand_latest()
    }
}

impl Core {
    /// Selects the latest snapshot to return, then gets the setup ID from the same scan so a
    /// background refresh can't cause a mismatch.
    fn added_folder_result(&self, folder: &Path) -> Result<AddedFolder, LayerglassError> {
        let snapshot = self.hand_latest()?;
        let setup = snapshot.scan.setup_of_folder(folder).map(str::to_owned);
        Ok(AddedFolder { snapshot, setup })
    }
}

#[cfg(test)]
#[path = "../tests/unit/folders.rs"]
mod tests;
