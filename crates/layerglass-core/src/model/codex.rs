//! Details specific to Codex items, including TOML configuration keys, directories for generated
//! memory, and command rules.
//!
//! `tools/codex/config/`, `tools/codex/memories.rs`, and `tools/codex/rules.rs` populate these
//! types and store them in the item's `detail`. See `model/mod.rs` for the attributes on these
//! types.

use serde::Serialize;

use super::{ConfigDomain, Folder, Use, Value};

/// A key in a Codex configuration file. The item name is the key as written, including dots, as in
/// `tui.theme`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct ConfigKey {
    /// Whether this key belongs to ordinary configuration or administrator requirements. Each has
    /// its own official table for looking up descriptions.
    pub domain: ConfigDomain,
    /// The key as listed in the configuration reference, such as `agents.<name>.description`. The
    /// interface uses it to look up the key's description. It's `None` if the reference doesn't
    /// list the key.
    pub doc_key: Option<String>,
    /// The reference lists a deeper key, such as `projects.<path>.trust_level` under `projects`.
    /// This keeps the interface from labeling a parent table "Not in the docs".
    pub documented_below: bool,
    /// The first group the catalog assigns under the top-level name, or `None` if it assigns none.
    pub topic: Option<String>,
    /// The value from the file with secrets already masked.
    pub value: Value,
    pub uses: Vec<Use>,
    /// Why the key has no effect here, or `None` if it takes effect.
    pub ignored: Option<ConfigIgnored>,
}

/// Why a key in the project's configuration file has no effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ConfigIgnored {
    /// Project configuration can't set this key. See "`config.toml`" at
    /// <https://learn.chatgpt.com/docs/config-file/config-reference>.
    NotInProject,
    /// In a linked worktree, hooks come from the corresponding directory in the main checkout.
    MainCheckoutHooks,
    /// The project isn't trusted, so Codex skips its `.codex/` directory. See
    /// <https://learn.chatgpt.com/docs/config-file/config-basic>.
    Untrusted,
    /// The system preference isn't marked as enforced by an administrator, so Codex doesn't load it
    /// as managed configuration.
    UnmanagedPreference,
    /// An administrator restricts providers, so provider definitions and addresses in user and
    /// machine configuration are ignored.
    ManagedProviders,
    /// The other setting controls permissions. Only one of `default_permissions` and `sandbox_mode`
    /// takes effect.
    OtherPermissions,
}

/// A directory where Codex generates memory. The item takes the directory's name. The documentation
/// doesn't specify filenames, so the list reflects the files actually present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Memories {
    pub folder: Folder,
    /// Keys in `config.toml` that turn memory on or off.
    pub switches: Vec<Use>,
}

/// A single `prefix_rule` in a rules file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CommandRule {
    /// The first few words of a command, with spaces between words and `|` between alternatives, as
    /// in `gh pr|issue view`.
    pub pattern: String,
    /// The justification given in the rule, or `None` if omitted.
    pub justification: Option<String>,
}

/// A rules file. The item uses the filename as its name. Rules are grouped by decision. See
/// <https://learn.chatgpt.com/docs/agent-configuration/rules>.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct CommandRules {
    /// Rules with `decision = "allow"` or no decision. Unrecognized decision strings are omitted
    /// from all three groups.
    pub allow: Vec<CommandRule>,
    /// Rules that ask first (`decision = "prompt"`).
    pub prompt: Vec<CommandRule>,
    /// Rules that forbid the command (`decision = "forbidden"`).
    pub forbidden: Vec<CommandRule>,
}
