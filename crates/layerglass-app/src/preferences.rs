//! Layerglass remembers the last setup viewed for each tool and whether windows use light, dark, or
//! system appearance. It saves these preferences in `preferences.json` alongside the list of
//! manually added folders in the app data folder (docs/security-model.md). If nothing has been
//! saved or the contents are corrupt, it uses defaults. It moves a corrupt file aside before
//! the next save. The system stores the UI language separately for each app (`AppleLanguages`) and
//! selects the app's strings at launch. Swift changes that setting directly.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use layerglass_core::model::{ShownSetup, ToolId};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{LayerglassError, MountedVolumes, data_file};

/// The name of the preferences file in the app data folder.
const FILE: &str = "preferences.json";

/// Layerglass preferences. Each entry missing from the file takes its default value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    /// The last setup viewed for each tool. If it's gone, the UI shows the tool's first setup.
    #[serde(deserialize_with = "read_setups", serialize_with = "write_setups")]
    pub shown: Vec<ShownSetup>,
    pub appearance: Appearance,
    /// The last tool the user explicitly selected. On first launch, the app chooses from the tools
    /// it discovers.
    #[serde(
        deserialize_with = "read_selection",
        skip_serializing_if = "unregistered"
    )]
    pub selected_tool: Option<ToolId>,
}

/// Limits the effect of unknown tool keys saved by other versions to this selection. A field of the
/// wrong type still counts as file corruption.
fn read_selection<'de, D: Deserializer<'de>>(input: D) -> Result<Option<ToolId>, D::Error> {
    Ok(Option::<String>::deserialize(input)?.and_then(|key| ToolId::try_from(key).ok()))
}

/// Reads the on-disk structure first, then drops tools this version doesn't recognize. Preserves
/// the other valid setups in their original order.
fn read_setups<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<ShownSetup>, D::Error> {
    #[derive(Deserialize)]
    struct SavedSetup {
        /// The stable name stored on disk.
        tool: String,
        /// An ID used only to restore the selection for the corresponding tool in a new snapshot.
        setup: String,
    }
    Ok(Vec::<SavedSetup>::deserialize(input)?
        .into_iter()
        .filter_map(|saved| {
            Some(ShownSetup {
                tool: ToolId::try_from(saved.tool).ok()?,
                setup: saved.setup,
            })
        })
        .collect())
}

/// Native callers can construct unknown numeric IDs. Skips saving the selection if no stable key
/// matches.
fn unregistered(tool: &Option<ToolId>) -> bool {
    tool.is_some_and(|id| id.descriptor().is_none())
}

/// Applies the same registration check as for the last selected tool so it won't write an empty
/// tool key the app can't recognize at the next launch.
fn write_setups<S: Serializer>(shown: &[ShownSetup], output: S) -> Result<S::Ok, S::Error> {
    output.collect_seq(shown.iter().filter(|row| row.tool.descriptor().is_some()))
}

/// The window's appearance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Reads preferences from the app data directory `folder`. If nothing has been saved or the
/// contents are corrupt, defaults to the first setup for each tool and the system appearance.
/// Returns an error if the directory or file can't be opened so the UI can offer a retry. Only
/// reads the file and leaves corrupt files in place.
pub fn read_preferences(
    folder: &Path,
    volumes: &dyn MountedVolumes,
) -> Result<Preferences, LayerglassError> {
    let _scope = layerglass_core::ReadScope::start_with(|| volumes.volumes());
    Ok(data_file::read(folder, FILE)?.unwrap_or_default())
}

/// Saves preferences in the app data directory `folder` for the next launch. Moves a corrupt
/// original to `preferences.json.unreadable` in the same directory before saving. Returns
/// `CantSave` if the write fails.
pub fn save_preferences(
    folder: &Path,
    volumes: &dyn MountedVolumes,
    value: &Preferences,
) -> Result<(), LayerglassError> {
    let _scope = layerglass_core::ReadScope::start_with(|| volumes.volumes());
    data_file::read_to_change::<Preferences>(folder, FILE)?;
    data_file::write(folder, FILE, value)
}

/// Resolves only the app's own data directory without initializing the configuration core or
/// querying tools.
pub(super) fn app_folder() -> Result<PathBuf, LayerglassError> {
    std::env::home_dir()
        .map(|home| home.join(crate::APP_SUPPORT).join(crate::APP_ID))
        .ok_or(LayerglassError::NoHome)
}

/// Reads preferences at launch as described in `read_preferences`.
#[uniffi::export]
pub fn read_app_preferences(
    volumes: Arc<dyn MountedVolumes>,
) -> Result<Preferences, LayerglassError> {
    read_preferences(&app_folder()?, volumes.as_ref())
}

/// Saves a complete set of preferences after each user change as described in `save_preferences`.
/// The window submits each set in the order of the changes.
#[uniffi::export]
pub fn save_app_preferences(
    volumes: Arc<dyn MountedVolumes>,
    value: Preferences,
) -> Result<(), LayerglassError> {
    save_preferences(&app_folder()?, volumes.as_ref(), &value)
}
