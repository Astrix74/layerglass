//! Diagnostics shown in place on the configuration page. Results reference only registered source
//! IDs. The same snapshot still opens the contents.

use serde::Serialize;

use super::{Kind, KindId, Lines, ParseError, ProjectSettings, Scope, SetupFile, ToolId, Written};

/// The result of checking a required local file. Describes the problem at the reference without
/// storing paths or commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ReferenceProblem {
    /// The target is confirmed missing.
    Missing,
    /// The symbolic link's target is confirmed missing or the links form a loop.
    BrokenLink,
    /// The target exists but isn't the required regular file.
    WrongType,
    /// Read permissions, mounts, resolution limits, or similar constraints prevented verification
    /// of the target.
    Unavailable,
    /// The target is a known network location, which the core never accesses.
    Network,
    /// Imports have reached the tool's depth limit.
    ImportLimit,
    /// The entry is a link whose target falls outside the current authorization.
    OutsideScope,
    /// The file has another hard link, so access can't be restricted to a single entry.
    MultipleLinks,
}

/// How certain the diagnosis is within the current view's scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticState {
    /// The issue is confirmed and affects the current scope, so the user can be prompted to address
    /// it.
    Problem,
    /// The issue is confirmed but its source isn't currently loaded. Only the corresponding file or
    /// item shows the explanation.
    Inactive,
    /// The available evidence doesn't establish a configuration error.
    Unknown,
}

/// The reason used to choose a message and remedy. Key names that resemble secrets are already
/// masked. Values from the file are excluded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum DiagnosticReason {
    Syntax {
        /// The line and column of the error and its predefined type.
        error: ParseError,
    },
    /// Reading or parsing reached a Layerglass limit.
    Limit,
    Unreadable,
    /// The result of checking a required reference.
    Reference {
        /// The confirmed failure or the reason verification wasn't possible.
        problem: ReferenceProblem,
    },
    /// The retrieved plist isn't a readable configuration dictionary.
    InvalidPlist,
    /// The retrieved preference isn't a supported Base64-encoded text configuration.
    InvalidPreference,
    /// The value containing the definition must be an object or list.
    Structure {
        expected: DefinitionShape,
    },
    /// A required field is missing or invalid.
    RequiredFields {
        /// Predefined field names without their values.
        fields: Vec<String>,
    },
    /// A Codex server mixes two transport configurations.
    TransportConflict,
    /// Multiple enabled language servers claim the same extension. Registration during the session
    /// determines which takes precedence.
    LanguageConflict {
        /// The conflicting file extension, including the leading period.
        extension: String,
    },
    /// A known setting can't take effect at this location.
    SettingLocation {
        allowed: Vec<Scope>,
    },
    InvalidSetting,
    /// The tool no longer supports this setting and rejects the entire configuration if it's
    /// present.
    PreventsStartup,
    /// The tool can't read this value and therefore rejects the entire configuration.
    RefusedValue {
        /// The invalid key. For a missing field, this identifies the table that should contain it.
        key: String,
        /// The index of the invalid item in this key's list, counting from 1. Absent if the entire
        /// value is invalid.
        place: Option<u32>,
        /// What's allowed here. Empty if the requirements can't be described clearly.
        expected: Vec<Expected>,
    },
    /// The selected provider is undefined or disallowed by the administrator.
    UnavailableProvider,
    /// The subagent name violates the tool's naming rules.
    AgentName,
    /// The header of a project or plugin file exceeds Claude Code's loading limit.
    HeaderTooLarge,
    /// The handler or connection type is unrecognized.
    UnknownType,
    /// The tool skips this kind of hook.
    SkippedHook,
    /// The enabled plugin has no local installation record.
    PluginMissing,
    /// The plugin is enabled but installation information is incomplete.
    PluginUnavailable,
    PluginConflict,
}

/// What's expected at the location of an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Expected {
    /// `true` or `false`.
    Switch,
    Text,
    Word {
        text: String,
    },
    Shortcut,
    Number,
    /// A number greater than zero. Decimals are allowed.
    Positive,
    /// A number within an inclusive range. Decimals are allowed.
    Between {
        least: String,
        /// The maximum value. Absent if there's no upper bound.
        most: Option<String>,
    },
    /// An integer within an inclusive range.
    Whole {
        least: i64,
        most: i64,
    },
    List,
    Table,
    Field {
        name: String,
    },
    /// The key must be absent.
    Absent,
}

/// The configuration container type identified by the reader. Fields and positions are checked
/// against the original file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum DefinitionShape {
    Object,
    List,
}

/// Locates an incomplete configuration structure in the file even when there's no item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FileDefinitionDiagnostic {
    pub kind: KindId,
    pub issue: DefinitionDiagnostic,
    /// The ID of the item containing the declaration. The list marks that row. If there's no
    /// corresponding item, the ID is absent and the file gets the marker.
    pub item: Option<String>,
    /// For issues that depend on a merge, lists only configurations that actually use the result.
    /// Empty for facts about the source file itself.
    pub contexts: Vec<DefinitionContext>,
}

/// The setup and project associated with evidence about a merged structure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DefinitionContext {
    pub setup: String,
    /// The project ID. Absent for merges on the tool page.
    pub project: Option<String>,
}

/// A structural issue the reader records while parsing a definition. The diagnostic query
/// determines whether it affects the current scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DefinitionDiagnostic {
    /// A stable identity for the declaration. Array entries use their structural position,
    /// independent of user-supplied configuration values.
    pub key: String,
    pub reason: DiagnosticReason,
    /// Where the problem occurs in the source. If no narrower range is available, the caller uses
    /// the entire item definition.
    pub written: Option<Written>,
    /// Other sources to check for the same issue.
    pub related: Vec<Written>,
    /// The issue causes the tool to reject the entire configuration, including all other items.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocks_configuration: bool,
}

impl DefinitionDiagnostic {
    /// Creates a diagnostic that affects only this definition and requires no other sources to be
    /// checked.
    pub(crate) fn new(key: String, reason: DiagnosticReason, written: Option<Written>) -> Self {
        Self {
            key,
            reason,
            written,
            related: Vec::new(),
            blocks_configuration: false,
        }
    }

    /// Groups missing or invalid required fields into one diagnostic at the declaration. Returns
    /// `None` for an empty list.
    pub(crate) fn required(
        key: String,
        fields: Vec<String>,
        written: Option<Written>,
    ) -> Option<Self> {
        (!fields.is_empty())
            .then(|| Self::new(key, DiagnosticReason::RequiredFields { fields }, written))
    }
}

/// IDs and ranges for locating evidence. All IDs come from the snapshot that returned the
/// diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSource {
    /// The file containing the declaration or the file that is itself at fault.
    pub file: String,
    /// The item for this declaration. Absent if the problem affects the whole file.
    pub item: Option<String>,
    /// The confirmed location in the source. Absent if only the file is known.
    pub lines: Option<Lines>,
}

/// A single diagnostic for the same root cause across the kind, item, and file contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationDiagnostic {
    /// An ID derived from the rule for this reason and the declaration's identity, independent of
    /// line numbers and raw values.
    pub id: String,
    /// The kind where the problem originates. The sidebar counts it only under this kind.
    pub kind: KindId,
    /// Whether the evidence confirms the issue and whether the source is currently in use.
    pub state: DiagnosticState,
    pub reason: DiagnosticReason,
    /// For a reference error, the path written in the file, as shown in the item detail view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The declaration that needs checking or correction.
    pub source: DiagnosticSource,
    /// Other sources to check alongside it, such as the other field in a merge conflict.
    pub related: Vec<DiagnosticSource>,
    /// Other file IDs for the same underlying source in this scope.
    pub aliases: Vec<String>,
    /// Other kinds whose status is uncertain because they depend on this source.
    pub affected: Vec<KindId>,
    /// Until the issue is fixed, the tool rejects the entire configuration, including all other
    /// items.
    pub blocks_configuration: bool,
}

/// Diagnostics for the setup selected on the tool page.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SetupDiagnostics {
    /// Reading and invocation rules derived from the same effective items as the diagnostics.
    pub facts: ScopeFacts,
    pub tool: ToolId,
    pub setup: String,
    pub diagnostics: Vec<ConfigurationDiagnostic>,
}

/// Data shared across the project page, computed once from the effective kinds.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ProjectConfiguration {
    pub kinds: Vec<Kind>,
    pub files: Vec<SetupFile>,
    pub settings: Option<ProjectSettings>,
    /// Diagnostics computed from the same kinds and files.
    pub diagnostics: Vec<ConfigurationDiagnostic>,
}

/// Findings shared by the This Mac and project views. Retaining IDs avoids passing the declaration
/// tree from the window back to the core.
#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ScopeFacts {
    pub order: super::ReadOrder,
    /// Kinds for which the evidence doesn't support a definite count.
    pub incomplete: Vec<KindId>,
    /// Invocation methods indexed by effective item ID.
    pub skills: std::collections::HashMap<String, super::SkillAccess>,
}
