//! Inputs and outputs of the rules layer, including the setup on screen, a row in the sidebar's
//! project list, visible changes between reads, and merged settings on the project page. The rules
//! layer (`src/rules/`) works entirely from the report. These types carry its results to the app
//! interface and a future command line for agents. See `model/mod.rs` for the attributes on these
//! types.

use serde::{Deserialize, Serialize};

use super::declaration::{Reason, State};
use super::{ConfigIgnored, FileMeta, KindId, Scope, SettingTrust, Source, ToolId, UseHow, Value};

/// The tool and setup on screen. The window shows one setup per tool at a time, defaulting to the
/// first setup for tools with no entry. The app saves the selection in preferences and restores it
/// the next time it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ShownSetup {
    pub tool: ToolId,
    /// The ID of the setup on screen.
    pub setup: String,
}

/// Visible changes between reads. An empty `named` means nothing visible changed, so the interface
/// has nothing to do.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ReportChange {
    /// Sorted, unique IDs of items and files to highlight briefly. Includes new items, items whose
    /// appearance changed, files whose contents changed, and items that consist of one such file.
    pub flash: Vec<String>,
    /// Files to mention at the bottom of the window, sorted by display path. Deleted files use
    /// metadata from the previous read.
    pub named: Vec<FileMeta>,
}

/// A sidebar row for an existing folder that was used, explicitly trusted, or selected for preview.
/// It combines records from the setups on screen.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProjectRow {
    /// Whether the current access grant from the system picker covers this project. Independent of
    /// tool usage and trust records.
    pub preview: bool,
    /// The project ID derived from the folder path, identical across tools.
    pub id: String,
    pub name: String,
    pub path: String,
    /// The most recent use across tools as a Unix timestamp in seconds, or `None` if no tool has a
    /// timestamp.
    pub last_used: Option<u64>,
    /// Every tool that recorded this folder, in report order.
    pub tools: Vec<ProjectTool>,
}

/// Facts one tool recorded about a project.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProjectTool {
    pub tool: ToolId,
    /// The tool's setup on screen. The project page gets this project from that setup.
    pub setup: String,
    /// Whether the tool was actually used here.
    pub used: bool,
    /// When the tool was last used here, as a Unix timestamp in seconds.
    pub last_used: Option<u64>,
    /// Whether the user trusted the project in this tool, or `None` if the tool has no record.
    pub trust: Option<bool>,
}

/// Merged settings on the project page's settings tab, covering Claude Code settings and Codex
/// configuration files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettings {
    /// Files included in the merge, each with its layer, in descending order of precedence.
    pub layered: Vec<LayeredFile>,
    /// Files shown on separate cards and excluded from the merge. These cover keyboard shortcuts,
    /// global configuration, profiles selected only at launch, and administrator requirements.
    pub apart: Vec<String>,
    /// Enabled configuration sources that can't be read. If any are present, merged values are for
    /// comparison only.
    pub unresolved: Vec<String>,
    /// Merged keys in order of first appearance.
    pub merged: Vec<MergedKey>,
    /// Every setting written in a file but excluded from the merge, along with the reason for each
    /// exclusion.
    pub not_counted: Vec<ExcludedSetting>,
    /// The effective key count on the project tab. Standalone files and excluded source rows appear
    /// separately.
    pub count: u32,
}

/// An original settings row in the project and the reason it's excluded from the effective
/// settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ExcludedSetting {
    /// The original row's item ID, which lets both the list and the detail view link back to the
    /// file.
    pub item: String,
    /// The reason the deciding rule supplies to the interface.
    pub reason: SettingExclusion,
}

/// How a setting's scope, project trust requirements, or administrator rules exclude an original
/// value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum SettingExclusion {
    /// The tool's own rules already explain why the declaration doesn't count.
    Rule { state: State, reason: Reason },
    /// The Claude Code settings documentation specifies other allowed locations.
    Scope { allowed: Vec<Scope> },
    /// The trust requirement for this Claude Code setting hasn't been met.
    Trust {
        /// The trust state found by the scan, including the evidence when trust can't be confirmed.
        state: SettingTrust,
    },
    /// Codex excludes this configuration entry under its own scope or trust rules.
    Codex {
        /// The reason Codex determined when reading the original row.
        reason: ConfigIgnored,
    },
    /// The managed Boolean setting doesn't accept the value in the file.
    ManagedBoolean,
    /// The administrator's value fails validation for this key.
    ManagedValue,
    /// A restriction in this managed file is invalid, so the associated grant is also revoked.
    InvalidRestriction,
    /// Claude Code treats null in a managed file as unset.
    ManagedNull,
    /// Another setting prevents this value from taking effect. For example, the administrator may
    /// allow only managed lists, or all hooks may be disabled.
    LockedBy {
        /// The setting that takes effect, named by its key in the settings reference.
        key: String,
    },
    /// The setting's precedence and source selection rules exclude this occurrence.
    SourceNotSelected,
}

/// A file included in the merge and the layer it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct LayeredFile {
    pub file: String,
    /// The file's layer, which can be managed, local, project, or personal.
    pub source: Source,
}

/// A settings key on the project page, including where it's written, which occurrence wins, and the
/// merged result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct MergedKey {
    pub key: String,
    /// The ID of the effective entry. When several entries combine, this is the ID of the one with
    /// the highest precedence.
    pub winner: String,
    /// IDs of all entries that define this key, in descending order of precedence.
    pub all: Vec<String>,
    /// Whether only the highest priority entry applies or several entries combine.
    pub how: MergeHow,
    /// The winning value when one source takes precedence. When several sources apply together,
    /// Claude Code and Codex supply the merged value. Other tools leave it empty so the interface
    /// can list each declaration separately using `all`.
    pub value: Option<Value>,
}

/// How to resolve a key defined in several places.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum MergeHow {
    /// Only the entry with the highest precedence applies.
    Wins,
    /// Several declarations take effect together. Each tool determines how to combine them.
    Combined,
}

/// An "Also configured for" entry. Another tool reads the same file on disk as the one shown here
/// or represented by this item. The detail column lists the other tool under "Also configured for"
/// and the row shows its small badge on the right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SharedWith {
    pub tool: ToolId,
    /// The ID on this page. When the item is the file itself, one entry uses the item ID and
    /// another uses the file ID.
    pub target: String,
    pub by: ToolId,
    /// The file ID in the other tool. The paths can differ, for example when each tool uses its own
    /// link.
    pub file: String,
    /// The other tool's item, present only when the file itself is an item there. Clicking it opens
    /// that item.
    pub item: Option<String>,
    /// The kind the interface switches to when opening the item, or `None` if there's no item.
    pub kind: Option<KindId>,
}

/// A "Used by" entry for an item or file another item uses. The detail column lists it under "Used
/// by".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct UsedBy {
    /// The ID of the item or file in use.
    pub target: String,
    pub by: String,
    /// How the item or file is used, such as importing, linking, running, selecting, enabling, or
    /// disabling it.
    pub how: UseHow,
}

/// The instruction file loading order shown on the project page (`rules::read_order`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ReadOrder {
    /// Files in the order they're read at session start. Each import immediately follows the file
    /// that imports it.
    pub now: Vec<ReadSlot>,
    /// IDs of items read on demand, including path-scoped rules, auto memory files other than
    /// `MEMORY.md`, and their imports.
    pub later: Vec<String>,
    /// Instructions the scan found but the current settings don't load. The detail view retains the
    /// reason for each.
    pub idle: Vec<String>,
}

/// A file read at session start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ReadSlot {
    pub item: String,
    /// The position in read order, starting at 1. Imported files follow the importing file and have
    /// no number, so this is `None`.
    pub number: Option<u32>,
}

/// One tool's entry point for reading the same physical file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SourceEntry {
    pub tool: ToolId,
    pub file: String,
    /// Whether there's evidence that the source applies in the current scope.
    pub selected: bool,
    /// The item that represents the file itself and its kind. Clicking it opens that item.
    pub item: Option<String>,
    pub kind: Option<KindId>,
}

/// All entry points to the same file, including sources that don't take effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SharedSource {
    /// The canonical file ID.
    pub real: String,
    /// Participating tools in registry order.
    pub entries: Vec<SourceEntry>,
    /// At least two tools are confirmed to use this source.
    pub applicable: bool,
}

/// References and source relationships produced together in a single query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScopeRelations {
    pub used_by: Vec<UsedBy>,
    /// Items and files that both tools use.
    pub shared: Vec<SharedWith>,
    /// Entry points to the same source, including files only one tool uses.
    pub sources: Vec<SharedSource>,
}
