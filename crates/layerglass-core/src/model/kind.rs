//! Configuration kinds from the official documentation and the items listed under each.
//!
//! Tool readers populate `Setup.kinds` and `Project.kinds`. The interface uses `KindId` for tabs
//! and `Detail` to select the detail view. See `model/mod.rs` for the attributes on these types.

use serde::{Deserialize, Serialize};

use super::{
    CommandRules, ConfigKey, Hook, Keybinding, LanguageServer, McpServer, Memories, Memory,
    OutputStyle, Plugin, Setting, Skill, Subagent, Theme, Workflow,
};

/// A configuration kind named as in the official documentation. The catalog provides the name,
/// documentation link, and description by tool and kind ID ([`crate::kind_info`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum KindId {
    /// CLAUDE.md files, the files they import, and rules. See
    /// <https://code.claude.com/docs/en/memory>.
    ClaudeMd,
    /// Output style files. See <https://code.claude.com/docs/en/output-styles>.
    OutputStyles,
    /// Skills and their legacy command format. See <https://code.claude.com/docs/en/skills>.
    Skills,
    /// Language servers, available only through plugins. See
    /// <https://code.claude.com/docs/en/plugins/code-intelligence>.
    CodeIntelligence,
    /// MCP servers. See <https://code.claude.com/docs/en/mcp>.
    Mcp,
    /// Subagent files. See <https://code.claude.com/docs/en/sub-agents>.
    Subagents,
    /// Saved dynamic workflow scripts. See <https://code.claude.com/docs/en/workflows>.
    Workflows,
    /// The only cross-session messaging setting, `crossSessionInbound`. See
    /// <https://code.claude.com/docs/en/cross-session-messaging>.
    Messaging,
    /// Hook handlers grouped by event. See <https://code.claude.com/docs/en/hooks>.
    Hooks,
    /// Installed plugins grouped by their source marketplace. See
    /// <https://code.claude.com/docs/en/plugins/loading>.
    Plugins,
    /// Settings files, the global configuration file, keyboard shortcuts, and custom themes. See
    /// <https://code.claude.com/docs/en/settings>.
    Settings,
    /// Codex's AGENTS.md. See <https://learn.chatgpt.com/docs/agent-configuration/agents-md>.
    CodexInstructions,
    /// Directories where Codex generates memory. See
    /// <https://learn.chatgpt.com/docs/customization/memories>.
    CodexMemories,
    /// Codex skills and their legacy custom prompt format. See
    /// <https://learn.chatgpt.com/docs/build-skills> and
    /// <https://learn.chatgpt.com/docs/custom-prompts>.
    CodexSkills,
    /// Codex MCP servers. See <https://learn.chatgpt.com/docs/extend/mcp>.
    CodexMcp,
    /// Codex subagents, called custom agents in the documentation. See
    /// <https://learn.chatgpt.com/docs/agent-configuration/subagents>.
    CodexSubagents,
    /// Codex plugins grouped by their source marketplace. See
    /// <https://learn.chatgpt.com/docs/plugins>.
    CodexPlugins,
    /// Codex hook handlers grouped by event. See <https://learn.chatgpt.com/docs/hooks>.
    CodexHooks,
    /// Codex command rules. See <https://learn.chatgpt.com/docs/agent-configuration/rules>.
    CodexRules,
    /// `config.toml`, its profile files, the machine's `/etc/codex/config.toml`, and
    /// `requirements.toml`. See "Configuration precedence" at
    /// <https://learn.chatgpt.com/docs/config-file/config-basic>.
    CodexConfig,
}

/// Everything read for one kind, shown on a single tab in the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Kind {
    pub id: KindId,
    /// IDs of files such as settings files that each appear on a separate card. The keys on the
    /// cards also appear in `items`.
    pub files: Vec<String>,
    /// Items listed under this kind in the order they were read.
    pub items: Vec<Item>,
    /// IDs of files the reader couldn't read or parse fully for this kind.
    pub unread: Vec<String>,
}

/// The group a row belongs to within its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ffi", uniffi(name = "ItemGroup"))]
#[serde(rename_all = "camelCase")]
pub enum Group {
    /// CLAUDE.md and the files it imports.
    ClaudeMd,
    /// Rules defined in `.md` files in the `rules/` directory.
    Rules,
    /// A key in a settings file or the global configuration file. Codex configuration keys also
    /// belong to this group.
    Settings,
    /// A keyboard shortcut in `keybindings.json`.
    Keybindings,
    /// A file in `themes/`.
    Themes,
    /// A file in `commands/`, the legacy format for skills.
    Commands,
    /// A file in `~/.codex/prompts/`, the legacy format for Codex skills.
    CodexPrompts,
    /// A skill in `~/.codex/skills/`. Codex still looks here even though the documentation no
    /// longer lists this directory.
    CodexOldSkills,
    CodexBundledSkills,
    /// This kind has no fixed groups. The list groups items by source.
    Plain,
}

/// Where an item comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// Set by an administrator for every user on this machine.
    Managed,
    User,
    /// Provided by a plugin identified by the item's `plugin` field.
    Plugin,
    /// Downloaded from the user's claude.ai account. See "Skills synced from claude.ai" at
    /// <https://code.claude.com/docs/en/skills>.
    Synced,
    /// Defined in the project for everyone working on it.
    Project,
    /// Defined in the project for this user alone, as in `CLAUDE.local.md`.
    Local,
    /// Recorded automatically by Claude Code for one project. See "Auto memory" at
    /// <https://code.claude.com/docs/en/memory>.
    AutoMemory,
}

/// A configuration item, either a whole file or a definition within a larger file, such as a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The item's ID, derived from identifying information such as its file and key name. It stays
    /// the same across reads.
    pub id: String,
    pub group: Group,
    pub source: Source,
    /// The ID of the plugin item that provides this item.
    pub plugin: Option<String>,
    /// The displayed name, such as a filename, key name, or keyboard shortcut.
    pub name: String,
    /// The item's source ID. Individual definitions use the containing file's ID. Codex memory uses
    /// a directory ID for paged browsing from the detail view.
    pub file: String,
    /// The lines of the declaration in its containing file. Codex instructions also use this to
    /// record the range read within the byte budget.
    pub lines: Option<Lines>,
    pub detail: Detail,
}

impl Item {
    /// Checks whether the item represents a whole file for sharing and refresh decisions. Even with
    /// a line range, a memory item or a declaration with a folder represents the whole file.
    pub(crate) fn represents_file(&self) -> bool {
        self.lines.is_none()
            || match &self.detail {
                Detail::Memory(_) => true,
                Detail::Declaration(row) => row.folder.is_some(),
                _ => false,
            }
    }

    /// Returns the item's `uses` list, including references from language servers and file-based
    /// declarations. Plugins and Codex memory directories supply their switches. Items without
    /// references return an empty slice.
    pub fn uses(&self) -> &[Use] {
        match &self.detail {
            Detail::Memory(memory) => &memory.uses,
            Detail::Setting(setting) => &setting.uses,
            Detail::Skill(skill) => &skill.uses,
            Detail::McpServer(server) => &server.uses,
            Detail::Subagent(agent) => &agent.uses,
            Detail::Hook(hook) => &hook.uses,
            Detail::LanguageServer(server) => &server.uses,
            Detail::ConfigKey(key) => &key.uses,
            Detail::Plugin(plugin) => &plugin.switches,
            Detail::Memories(memories) => &memories.switches,
            // Match every variant explicitly so the compiler prompts us to revisit this code when a
            // new kind is added.
            Detail::Declaration(row) => &row.uses,
            Detail::Keybinding(_)
            | Detail::Theme(_)
            | Detail::OutputStyle(_)
            | Detail::Workflow(_)
            | Detail::CommandRules(_) => &[],
        }
    }
}

/// An inclusive range of line numbers. Lines are numbered from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Lines {
    pub from: u32,
    pub to: u32,
}

/// Details specific to one type of item. Each variant represents one type and determines which
/// detail view the interface shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
// In JSON, the `k` field holds the variant name alongside the inner type's fields (see
// `model/mod.rs`).
#[serde(tag = "k", rename_all = "camelCase")]
pub enum Detail {
    /// Whether the declaration takes effect in the selected scope, the evidence, and related
    /// sources as reported by the adapter.
    Declaration(Declaration),
    /// CLAUDE.md, an imported file, a rule, or Codex's AGENTS.md.
    Memory(Memory),
    /// A key in a Claude Code settings file or its global configuration file.
    Setting(Setting),
    /// A keyboard shortcut in `keybindings.json`.
    Keybinding(Keybinding),
    /// A custom theme in `themes/`.
    Theme(Theme),
    /// A skill, a command, or a Codex custom prompt.
    Skill(Skill),
    LanguageServer(LanguageServer),
    Plugin(Plugin),
    OutputStyle(OutputStyle),
    McpServer(McpServer),
    Subagent(Subagent),
    Workflow(Workflow),
    Hook(Hook),
    ConfigKey(ConfigKey),
    /// A directory where Codex generates memory.
    Memories(Memories),
    CommandRules(CommandRules),
}

/// How an item uses something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum UseHow {
    /// An `@path` import, read along with the file that imports it.
    Import,
    /// A Markdown link, read only when needed.
    Link,
    /// A setting's value selects the target, as when `theme` selects a custom theme.
    Select,
    /// A setting turns the target on or off, as `enabledPlugins` does for a plugin.
    Switch,
    /// The command names this file as the program to run.
    Run,
    /// The command references this file as an argument. The static reader records that
    /// relationship.
    Argument,
    /// A command that produces credentials references this file, so it opens only when the user
    /// clicks it.
    Credential,
    /// The subagent loads this skill at startup. See `skills` at
    /// <https://code.claude.com/docs/en/sub-agents>.
    Preload,
    /// The subagent stores memory here. See `memory` at
    /// <https://code.claude.com/docs/en/sub-agents>.
    Memory,
    /// A key contains the target, as `hooks` contains individual handlers.
    Has,
}

/// Whether the referenced target was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum UseState {
    /// The referenced target was found.
    Found,
    Missing,
    /// The import exceeds four levels, so Claude Code won't read it. See
    /// <https://code.claude.com/docs/en/memory>.
    TooDeep,
    /// Claude Code doesn't follow references to network locations and Layerglass doesn't query
    /// them.
    Network,
    /// Restrictions in the current read environment prevent verification of the target.
    Unavailable,
    /// The link points to an existing folder, which can't be opened as a file.
    Folder,
    /// Only a name is available. Nothing on this Mac has that name, as can happen with a tool's
    /// built-in skill.
    NameOnly,
}

/// Something an item references, such as an import, a link, a selection made by a setting, or a
/// file in a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Use {
    pub how: UseHow,
    /// The reference as written in the file, such as `@~/notes/policy.md` or `custom:paper`.
    pub text: String,
    pub state: UseState,
    pub item: Option<String>,
    pub file: Option<String>,
    /// A confirmed problem with a required target or the reason the target can't currently be
    /// verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<super::ReferenceProblem>,
    /// The location of the reference itself in the source, recorded separately from the target file
    /// ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<super::Written>,
}

/// A declaration from a file-based tool, including its category, scope, whether it's expected to
/// take effect, and why. Native windows use the enum values to localize the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Declaration {
    /// The tool this source belongs to, used to look up the official description.
    pub tool: super::ToolId,
    pub category: super::declaration::Category,
    pub scope: super::declaration::Scope,
    /// Whether the declaration is expected to take effect.
    pub state: super::declaration::State,
    /// An obstacle to reading the entry itself. Excludes dependencies and session conditions.
    pub problem: Option<super::ReferenceProblem>,
    /// The static evidence for the conclusion or the missing condition.
    pub reason: super::declaration::Reason,
    /// The declaration's own description from front matter or the configuration's `description`
    /// field, with secrets already masked.
    pub description: Option<String>,
    /// The directory where the scan found the item. Items defined in configuration files omit this
    /// field and are grouped by file.
    pub folder: Option<super::declaration::Folder>,
    /// The actual location if the entry is a symbolic link or is inside a linked directory. If the
    /// entire directory is a link, `folder` holds that information.
    pub link: Option<String>,
    /// Relationships to other declarations and files, with the most direct one first.
    pub relations: Vec<super::declaration::Relation>,
    /// How to invoke a skill, command, or agent that takes effect in the current scope.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invocation: Option<super::Invocation>,
    /// A setting, connection details, or another value read from the source at the declaration's
    /// location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<super::declaration::Content>,
    /// Fields from front matter, a manifest, or a configuration object that aren't already
    /// displayed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<super::Field>,
    /// The catalog group containing the field descriptions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<super::FieldOwner>,
    /// The folder containing the item. Its contents are read when the user expands it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contents: Option<super::Folder>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<Use>,
    /// Short text shown in the list when there's no `content`, such as a plugin version, a rule
    /// trigger, or an agent's workspace.
    pub value: Option<String>,
}
