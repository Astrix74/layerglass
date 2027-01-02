//! Definitions of output styles, MCP servers, subagents, dynamic workflows, and hooks.
//!
//! The corresponding readers in `tools/claude/` and `tools/codex/` populate these types and store
//! them in the item's `detail`. Where both tools use the same format (MCP servers, subagents, and
//! hooks), they share a type as well as the list and detail views. See `model/mod.rs` for the
//! attributes on these types.

use serde::Serialize;

use super::{Field, Use, Value};

/// An output style file. The item takes its name from the `name` field or falls back to the
/// filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct OutputStyle {
    /// The `description` field in the front matter.
    pub description: Option<String>,
    /// The `outputStyle` setting selects this style or its plugin enforces it. See
    /// <https://code.claude.com/docs/en/output-styles>.
    pub in_use: bool,
    pub fields: Vec<Field>,
}

/// Why a declared MCP server isn't loaded or its status is unknown, based on each tool's MCP and
/// administrator configuration documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum McpOff {
    /// The administrator's `managed-mcp.json` allows only the servers it defines.
    ManagedOnly,
    /// The administrator supplied a server with the same name, which takes precedence.
    Replaced,
    /// The Codex server has `enabled = false`.
    Disabled,
    /// The Codex setting `plugins.<plugin>.mcp_servers.<name>.enabled = false` disables the plugin
    /// server.
    PluginDisabled,
    /// The Codex server's name or connection identity doesn't meet the allow list requirements in
    /// requirements.toml.
    Requirement,
    /// Codex administrator requirements can't be read or parsed, so it's unclear whether the server
    /// may load.
    UnknownRequirements,
    /// A configuration file that contributes to the server settings can't be read.
    UnknownConfig,
    /// The server matches Claude's `deniedMcpServers`. Deny rules take precedence over allow rules.
    Denied,
    /// Claude's `allowedMcpServers` is configured and the server doesn't meet the applicable name,
    /// command, or address conditions.
    NotAllowed,
    /// The administrator's `strictPluginOnlyCustomization` setting disables MCP servers from this
    /// source.
    PluginOnly,
    /// The startup environment affects Claude's allow or deny list or the connection identity. The
    /// available files can't determine whether the server matches.
    UnknownPolicy,
    /// Managed servers in the remote cache require confirmation from the policy service. Local
    /// files can't establish whether the service has confirmed them for this session.
    NeedsConfirmation,
    /// A `managedMcpServers` item doesn't have the documented structure for a remote server.
    InvalidManaged,
    /// A server in the project's `.mcp.json` that no one has approved yet. See "Project scope" at
    /// <https://code.claude.com/docs/en/mcp>.
    NotApproved,
    /// The Git tracking status of local settings can't be read, so it's unclear whether their
    /// approval of the project server takes effect.
    UnknownLocalTrust,
    /// The server appears in `disabledMcpServers`, a per-project list stored in the global
    /// configuration file. See "Disable a server without removing it" at
    /// <https://code.claude.com/docs/en/mcp>.
    DisabledHere,
    /// A server from the project's `.mcp.json` appears in `disabledMcpjsonServers`.
    Rejected,
    /// On the project page, a higher-priority scope defines a server with the same name. See "Scope
    /// hierarchy and precedence" at <https://code.claude.com/docs/en/mcp>.
    Overridden,
    /// The Claude Code server specifies a `url` but no `type`. Claude Code treats servers without a
    /// `type` as stdio servers, so it considers this a configuration error and skips the server
    /// without connecting. See <https://code.claude.com/docs/en/mcp>.
    UrlWithoutType,
}

/// An MCP connection defined in a lower Codex configuration layer. A project can override just the
/// enabled state, environment variables, or other individual fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct McpTransportSource {
    /// The scope that supplies the startup command, arguments, or remote address.
    pub source: super::Source,
    pub file: String,
    /// The item ID of the server declaration in that source, used to locate the original
    /// declaration directly.
    pub item: String,
}

/// An MCP server. The item takes the server's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    /// For a declaration merged across layers, access to one file alone doesn't authorize a check.
    pub combined: bool,
    /// If another file supplies the command or address after merging, retains that declaration's
    /// identity. The current item's source still points to the overriding file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_transport: Option<McpTransportSource>,
    /// If another file supplies the startup arguments after merging, retains that declaration's
    /// identity. The program and its arguments can come from separate files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_arguments: Option<McpTransportSource>,
    /// A problem that can be located in the configuration structure. Merged fields retain their
    /// individual sources.
    pub diagnostic: Option<super::DefinitionDiagnostic>,
    /// The transport as specified by `type`, such as `stdio`, `http`, `sse`, or `ws`. If `type` is
    /// absent, each tool follows its documented rules. Claude Code always assumes `stdio`. Codex
    /// uses `stdio` for `command`, `http` for `url`, and an empty string if neither is present.
    pub transport: String,
    /// The program to start and its arguments joined on one line.
    pub command: Option<String>,
    /// The remote server address with secrets already masked.
    pub url: Option<String>,
    /// Environment variables in `env` passed to the server, with secrets in their values already
    /// masked.
    pub env: Option<Value>,
    /// Request headers sent when connecting (`headers` in Claude Code and `http_headers` in Codex),
    /// with secrets in their values already masked.
    pub headers: Option<Value>,
    pub fields: Vec<Field>,
    /// Files referenced in the command.
    pub uses: Vec<Use>,
    /// Why the server doesn't load or why it's unclear whether it can load. This is `None` when the
    /// configuration allows loading.
    pub off: Option<McpOff>,
}

/// Why Claude Code silently skips a subagent file (see "Subagent files Claude Code skips" at
/// <https://code.claude.com/docs/en/sub-agents>) or which required field a Codex subagent lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum AgentSkip {
    /// The administrator's `strictPluginOnlyCustomization` setting blocks subagents from this
    /// source.
    PluginOnly,
    /// The file lacks `name` or has no front matter at all, so it counts as documentation stored
    /// alongside subagents.
    NoName,
    /// The `name` starts with `-`, contains `:`, or exceeds 256 characters.
    BadName,
    /// The header of a project or plugin file exceeds Claude Code's loading limit.
    HeaderTooLarge,
    /// The file has a `name` but no `description`. Both tools use this reason.
    NoDescription,
    /// The Codex subagent lacks the `name` required in every subagent file.
    NoRequiredName,
    /// The Codex subagent lacks the `developer_instructions` required in every subagent file.
    NoInstructions,
    /// Multiple valid definitions share a name in the same agents directory tree, so it's unclear
    /// which one loads.
    SharedName,
    /// On the project page, a higher-priority scope defines a subagent with the same name. See
    /// <https://code.claude.com/docs/en/sub-agents>.
    Overridden,
}

/// A subagent file. The item takes its name from the `name` field or falls back to the filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Subagent {
    /// A required field known to be missing or a name the tool can't use.
    pub diagnostic: Option<super::DefinitionDiagnostic>,
    /// The `description` field.
    pub description: Option<String>,
    /// The name used to invoke a plugin subagent, such as `codex:codex-rescue`.
    pub scoped_name: Option<String>,
    /// Other front matter fields in source order. For Codex subagents, these are the other keys in
    /// the TOML file.
    pub fields: Vec<Field>,
    /// The skills the subagent preloads and where it stores memory.
    pub uses: Vec<Use>,
    /// Why the subagent won't load, or `None` if it will.
    pub skip: Option<AgentSkip>,
}

/// A saved dynamic workflow script. The item takes its name from `meta.name` or falls back to the
/// filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    /// `meta.description`.
    pub description: Option<String>,
    /// The command to enter, such as `/review-changes`.
    pub command: String,
    /// The title of each phase in `meta.phases`.
    pub phases: Vec<String>,
}

/// Why a declared hook doesn't run or its status is unknown, based on each tool's hook and
/// administrator configuration documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum HookOff {
    /// The user's Codex configuration explicitly disables this hook by source and handler location.
    Disabled,
    /// Another copy of a plugin with the same name registered the entire set of JSON hooks first.
    PluginNameTaken,
    /// The order of plugins with the same name depends on unsaved session sources, so it's unclear
    /// which copy's hooks are registered.
    UnknownPluginOrder,
    /// The administrator's `strictPluginOnlyCustomization` setting blocks hooks from this source.
    PluginOnly,
    /// The required `type` is missing or doesn't name a supported handler type. The original fields
    /// remain visible in full.
    InvalidType,
    /// The administrator's source selection rules exclude hooks from this source.
    ManagedSource,
    /// The `disableAllHooks` setting in Claude Code prevents this hook from running.
    DisableAllHooks,
    /// With `allowManagedHooksOnly` set in Claude Code, only administrator hooks run.
    AllowManagedHooksOnly,
    /// The Claude Code HTTP hook's URL doesn't match the allow list.
    HttpUrlBlocked,
    /// An allow list exists, but the local configuration doesn't establish the URL used in the
    /// session.
    UnknownHttpUrl,
    /// The skill or subagent that owns this hook is disabled or replaced by another definition with
    /// the same name.
    ComponentInactive,
    /// Claude Code skips hooks in the front matter of plugin subagents.
    PluginAgentHooks,
    /// The folder containing the project subagent hasn't been trusted separately yet.
    NeedsAgentTrust,
    /// Whether a project skill's hook is registered depends on how this session started.
    UnknownProjectHookTrust,
    /// An enabled Codex configuration source can't be read, so the current state is unconfirmed.
    UnknownConfig,
    /// Codex has `[features] hooks = false`. See "Turn hooks off" at
    /// <https://learn.chatgpt.com/docs/hooks>.
    FeatureOff,
    /// With `allow_managed_hooks_only` in Codex's `requirements.toml`, only administrator hooks
    /// run. See "Managed hooks from `requirements.toml`" at <https://learn.chatgpt.com/docs/hooks>.
    CodexManagedOnly,
    /// Codex administrator requirements can't be read or parsed, so it's unclear whether the hook
    /// may run.
    UnknownRequirements,
}

/// A hook handler. The item's name is the first line of what the handler runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    /// The matching group's original zero-based index within the event, checked together with the
    /// file version.
    pub group_index: u32,
    /// The handler's original zero-based index within its matching group.
    pub handler_index: u32,
    /// The declaration ID derived from the file and structural path. Editing the handler's contents
    /// leaves it unchanged.
    pub definition: String,
    /// The result of checking the handler's required fields and types.
    pub diagnostic: Option<super::DefinitionDiagnostic>,
    /// The event this hook handles, such as `PreToolUse`.
    pub event: String,
    /// The group's `matcher`, or `None` if omitted.
    pub matcher: Option<String>,
    /// The handler type as specified by `type`, one of `command`, `http`, `mcp_tool`, `prompt`, or
    /// `agent`. Empty if omitted, with the reason in `off`.
    pub handler: String,
    /// The full command, array containing the program and its arguments, URL, tool, or prompt the
    /// handler runs. Secrets are already masked throughout.
    pub runs: String,
    /// The optional top-level `description` in the plugin's hooks file. See "Plugin scripts" at
    /// <https://code.claude.com/docs/en/hooks>.
    pub description: Option<String>,
    /// Links a hook from Markdown front matter to its parent skill or subagent. Hooks in settings
    /// and plugin JSON have no such dependency.
    pub context: Option<HookContext>,
    pub fields: Vec<Field>,
    /// Files referenced in the command.
    pub uses: Vec<Use>,
    /// Why the hook doesn't run or why it's unclear whether it can run. This is `None` when the
    /// configuration allows it to run.
    pub off: Option<HookOff>,
}

/// A hook in front matter joins the session only after its parent component is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HookContext {
    /// The item ID of the parent skill or subagent for navigation from the detail view.
    pub item: String,
    /// The parent component's display name for the current configuration.
    pub name: String,
    /// Whether the parent component is a skill or a subagent.
    pub kind: super::KindId,
}
