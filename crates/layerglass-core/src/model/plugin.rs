//! Plugins and the language servers that only plugins can provide. See
//! <https://code.claude.com/docs/en/plugins/loading>,
//! <https://code.claude.com/docs/en/plugins/manifest-reference>, and
//! <https://code.claude.com/docs/en/plugins/code-intelligence>.
//!
//! Both `tools/claude/plugins/` for Claude Code and `tools/codex/plugins.rs` for Codex populate
//! `Plugin`. Only Claude Code supplies `LanguageServer`. See `model/mod.rs` for the attributes on
//! these types.

use serde::Serialize;

use super::{Field, Folder, Use, Written};

/// Whether the plugin is enabled and present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum PluginState {
    On,
    /// The plugin can't load because its manifest is missing, corrupt, or has fields that don't
    /// meet the tool's requirements.
    Invalid,
    /// The installed tool version falls outside the range declared in the manifest.
    Incompatible,
    Off,
    /// Settings enable the plugin, but it's missing from this Mac.
    Missing,
    /// The plugin is enabled, but available installation records can't confirm it's installed.
    InstallationUnknown,
    /// Claude Code won't load the plugin because its `plugin.json` conflicts with its marketplace
    /// entry. See "How entry fields combine with plugin.json" at
    /// <https://code.claude.com/docs/en/plugins/manifest-reference>.
    Conflict,
    /// Claude Code has an installation record, but settings don't enable the plugin. In Codex,
    /// `config.toml` has no toggle for the plugin, so its source determines whether it's enabled.
    /// See `plugins._default.enabled` at
    /// <https://learn.chatgpt.com/docs/config-file/config-reference>.
    NoSwitch,
    /// The administrator's policy on custom or marketplace sources blocks loading this plugin from
    /// the Skills directory.
    Restricted,
    /// Plugins in the project's Skills directory load only once the working directory itself is
    /// trusted.
    Untrusted,
    /// Loading a worktree directory plugin depends on where the terminal or Desktop started. Local
    /// configuration can't confirm where this session started.
    ContextUnknown,
    /// A marketplace or personal directory plugin with the same name takes precedence over the copy
    /// in this directory.
    Shadowed,
}

/// A plugin. The item name is the part of its ID before `@`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Plugin {
    /// `<name>@<marketplace>`, as written in the settings file.
    pub plugin_id: String,
    /// The marketplace name after `@`. Plugins in the Skills directory use `skills-dir`.
    pub marketplace: String,
    pub state: PluginState,
    /// The version number from the installation record for Claude Code or the manifest for Codex.
    pub version: Option<String>,
    /// The plugin's own description (`description`).
    pub description: Option<String>,
    /// The remaining manifest fields in their original order. Declared components have their own
    /// rows and are omitted here.
    pub fields: Vec<Field>,
    /// Monitors, themes, and settings objects bundled with the plugin. Each retains its full value
    /// tree and actual location in the file.
    pub components: Vec<Field>,
    /// The plugin's entry in `installed_plugins.json`. Codex has no such record, so this is `None`.
    pub record: Option<Written>,
    /// Settings that enable or disable the plugin.
    pub switches: Vec<Use>,
    /// The entire plugin directory, or `None` if it's missing from this Mac.
    pub folder: Option<Folder>,
}

/// A language server declared by a plugin. The item takes the server's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct LanguageServer {
    /// The program to start and its arguments on one line.
    pub command: String,
    /// File references in the program declaration that can be verified locally.
    pub uses: Vec<super::Use>,
    /// The file extensions the server handles and the language for each.
    pub languages: Vec<ServedLanguage>,
    pub fields: Vec<Field>,
}

/// A file type the language server handles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ServedLanguage {
    /// The file extension as written, such as `.rs`.
    pub extension: String,
    /// The language name for this file type as written, such as `rust`.
    pub language: String,
}
