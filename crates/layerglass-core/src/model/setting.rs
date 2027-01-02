//! Settings keys and values, keyboard shortcuts, and custom themes.
//!
//! `tools/claude/settings/` populates these types. Other readers also use `Value`, including for
//! Codex configuration keys. See `model/mod.rs` for the attributes on these types.

use serde::Serialize;

use super::{Use, Written};

/// A key in a settings file or global configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    /// The key path, such as `model` or `permissions.allow`.
    pub key: String,
    /// The group the catalog assigns to this key, or `None` if the documentation doesn't list it.
    pub topic: Option<String>,
    /// The files where this key or its specified value takes effect if it applies only elsewhere.
    /// Empty if it applies here.
    pub only_in: Vec<Scope>,
    /// Whether the setting meets its trust requirement. The original row, project merge, and
    /// component approval share this decision.
    pub trust: SettingTrust,
    /// Whether the documented format permits this value. The check applies only when the allowed
    /// values are fixed and a mistake would change the result. All other keys get `true`.
    pub valid: bool,
    /// The value as written in the file, with secrets masked.
    pub value: Value,
    /// What this value selects, such as the custom theme selected by `theme`.
    pub uses: Vec<Use>,
}

/// A setting's trust requirement under the local settings and workspace trust rules in Claude
/// permissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum SettingTrust {
    /// The trust requirement is met or the setting doesn't need to wait for trust.
    Satisfied,
    /// The project itself must be trusted first. The setting doesn't currently count toward
    /// effective settings.
    Required,
    /// Local Git information is insufficient to determine whether the permission setting takes
    /// effect.
    Unknown {
        /// Why the decision couldn't be made. The interface translates the reason.
        reason: LocalTrustIssue,
    },
}

/// Why reading Git metadata alone can't establish whether local settings meet their trust
/// requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum LocalTrustIssue {
    /// A file is unreadable, a source is outside the allowed scope, or the Git directory points to
    /// an inaccessible location.
    Unreadable,
    /// The Git directory, configuration, index, or reference index is incomplete or fails
    /// validation.
    Invalid,
    /// The metadata exceeds the read limit or the memory allocation limit for parsing.
    TooLarge,
    /// The sparse index collapses the target directory into a tree, so the current index doesn't
    /// list the target file.
    SparseIndex,
}

/// A category of settings files that a tool looks up separately in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ConfigDomain {
    Config,
    Requirements,
    Terminal,
    Agent,
}

/// The kinds of files that can contain a settings key, using the names in the documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// `~/.claude/settings.json`.
    User,
    /// The project's `.claude/settings.json`.
    Project,
    /// The project's `.claude/settings.local.json`.
    Local,
    Managed,
    /// `~/.claude.json`.
    Global,
}

/// A value from a file, with secrets masked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Value {
    /// The file and lines containing the original value. A container assembled across files has no
    /// single source.
    pub written: Option<Written>,
    pub shape: Shape,
    /// The string contents or the number, `true`, `false`, or `null` as written. Empty for lists
    /// and objects.
    pub text: String,
    /// The position among the file's masked values, starting at 0, when the entire text is a single
    /// masked value.
    pub secret: Option<u32>,
    pub count: u32,
    /// All descendants, with parents before children. `depth` gives the level relative to the root
    /// value.
    pub entries: Vec<Entry>,
}

/// The form of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    String,
    /// A number, `true`, `false`, or `null`.
    Literal,
    List,
    Map,
}

/// An entry in a list or object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// A stable ID derived from the file ID and structural path. Adding blank lines or changing the
    /// value leaves it unchanged.
    pub id: String,
    /// The level relative to the root value. Direct children start at 0 and each deeper level adds
    /// 1.
    pub depth: u32,
    /// The entry's name in an object, or `None` in a list.
    pub name: Option<String>,
    /// The file and line numbers of the original value. Merged containers have no single source,
    /// but their children retain their individual sources.
    pub written: Option<Written>,
    pub shape: Shape,
    /// The string contents or the number, `true`, `false`, or `null` as written. Empty for lists
    /// and objects.
    pub text: String,
    /// The position among the file's masked values, starting at 0, when the entire text is a single
    /// masked value.
    pub secret: Option<u32>,
    pub count: u32,
}

/// A keyboard shortcut in `keybindings.json`. The key combination is the item name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Keybinding {
    /// The context where the shortcut applies, such as `Chat`.
    pub context: String,
    /// The action it runs, or `None` if the file uses `null` to unbind the key.
    pub action: Option<String>,
}

/// A custom theme file. The item name is the filename without `.json`, which also identifies the
/// theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    /// The `name` field, shown in `/theme`.
    pub label: Option<String>,
    /// The `base` field, which identifies the preset the theme builds on.
    pub base: Option<String>,
    /// Names of the colors the theme changes in `overrides`, in the order written.
    pub overrides: Vec<String>,
}
