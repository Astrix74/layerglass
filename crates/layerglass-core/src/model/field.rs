//! A field in front matter or a JSON object and a location within a larger file.
//!
//! The detail column uses `Field` to list the fields defined by the item itself. `Written` records
//! which lines contain a definition, such as a plugin's record in `installed_plugins.json`. See
//! `model/mod.rs` for the attributes on these types.

use serde::Serialize;

use super::{Lines, Value};

/// The type of item that owns the field. Its name matches the list name in the field table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum FieldOwner {
    Skill,
    Command,
    Subagent,
    OutputStyle,
    Hook,
    LanguageServer,
    Plugin,
    McpServer,
    Provider,
}

/// A field as written in the file, with secrets already masked. The interface uses the field name
/// to look up the official description in the field table in `catalog/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// The field name as written in the file.
    pub name: String,
    /// The full field value, including nested content and the actual source of each item.
    pub value: Value,
    /// The field retains its original value but has no effect because of the current source or
    /// administrator policy.
    pub ignored: Option<FieldOff>,
}

/// Why a declared field has no effect. The interface uses the same reason to select an English or
/// Chinese explanation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum FieldOff {
    /// Plugin subagents don't support this field, per plugins/components.
    PluginSubagent,
    /// The Codex subagent inherits this setting from the main session, per the Codex subagents
    /// documentation.
    MainSession,
    /// When an administrator locks down hooks, hooks and tool preapprovals from this source have no
    /// effect.
    PluginOnly,
    /// Background monitors from plugins in the project directory don't load, per the project plugin
    /// restrictions in plugins/loading.
    RepositoryMonitor,
}

/// Where a definition appears within a larger file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Written {
    pub file: String,
    pub lines: Lines,
}
