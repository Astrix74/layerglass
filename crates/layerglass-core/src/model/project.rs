//! A project recorded by a tool includes only what that project adds to the setup. `Setup` holds
//! what applies to all projects. The rules layer combines the two in `rules::effective_kinds`
//! according to the official documentation.
//!
//! `tools/claude/project/` and `tools/codex/project.rs` populate these types in `Setup.projects`.
//! See `model/mod.rs` for the attributes on these types.

use serde::Serialize;

use super::{Item, Kind, ProjectSettings, SetupFile, Use};

/// A project as seen by one setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// Whether the user selected the project during this Layerglass session. This is independent of
    /// usage history, trust, and tool approval.
    pub preview: bool,
    /// An ID derived from the folder path. The same project has the same ID across tools, so the
    /// sidebar can combine them into one row.
    pub id: String,
    pub name: String,
    pub path: String,
    /// The tool recorded the project, but the folder is now missing.
    pub gone: bool,
    /// Whether the user has trusted the project, or `None` if the tool has no record.
    pub trust: Option<bool>,
    /// Whether the tool records use of this folder, such as a Claude Code `lastSessionId`, a Codex
    /// session, or a project added in the Codex app. Trust alone leaves this `false`, but
    /// `rules/projects.rs` still lists existing folders that are explicitly trusted or previewed.
    pub used: bool,
    /// Last known use of this tool in the folder, in Unix seconds. The reader may use a recorded
    /// timestamp or a session file's modification time. `None` means no time is available.
    pub last_used: Option<u64>,
    /// What the project adds, grouped by kind in setup order. Keeps the Codex MCP kind when
    /// recalculated for the project, even without valid items, so Health can distinguish diagnostic
    /// scopes.
    pub kinds: Vec<Kind>,
    /// Every file the project adds to the "Source files" tab.
    pub files: Vec<SetupFile>,
    /// Plugins the project enables or disables, overriding personal settings.
    pub plugin_switches: Vec<PluginSwitch>,
    /// IDs of personal items a file-based tool still reads in this project, in project page order.
    /// This list is empty for Claude Code and Codex because their project pages show all personal
    /// items.
    pub inherited: Vec<String>,
    /// IDs of files read in this project that have no items, such as plugin installation records.
    /// The project page lists them under "Source files".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without_items: Vec<String>,
    /// Setup items that differ when read in this project, such as hooks disabled by project
    /// settings. Unchanged items aren't duplicated. A change to instruction mode or exclusions
    /// retains the entire group of inherited instructions.
    pub restated: Vec<Item>,
    /// Effective settings computed during this scan under the tool's rules. The reader and the
    /// interface use the same result to determine which switches are on.
    pub settings: Option<ProjectSettings>,
}

/// A plugin the project settings enable or disable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct PluginSwitch {
    pub plugin: String,
    /// `true` if the plugin is enabled in this project, `false` if disabled.
    pub on: bool,
    /// The settings that explicitly enable or disable the plugin.
    pub uses: Vec<Use>,
}
