//! File-based tool readers use these enums for categories, scopes, states, and reasons. Rule
//! evaluation, diagnostics, search, and both native windows share the same values. The windows use
//! them to select English or Chinese text.
use super::{ConfigDomain, KindId, Value};
use serde::Serialize;

/// Registers enum values, meanings, and stable keys in one place. Reports, search, and tests with
/// fixed expectations use the keys. Native windows receive the enums directly, so compilation fails
/// if any variant lacks a translation. `$ffi` is the Swift type name, prefixed to avoid collisions
/// with other report scopes and states.
macro_rules! keys {
    ($(#[$meta:meta])* $name:ident as $ffi:literal { $($variant:ident => $key:literal, $meaning:literal;)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        #[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
        #[cfg_attr(feature = "ffi", uniffi(name = $ffi))]
        pub enum $name {
            $(#[doc=$meaning] $variant,)*
        }

        impl $name {
            /// A language-independent key for IDs, search, and serialization.
            pub fn key(self) -> &'static str {
                match self { $(Self::$variant => $key,)* }
            }
        }

        impl serde::Serialize for $name {
            /// Serializes the key so renaming an enum doesn't affect existing reports.
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.key())
            }
        }
    }
}

keys! {
    /// What static configuration establishes about whether a declaration takes effect. Says nothing
    /// about process or network state.
    State as "DeclarationState" {
        Declared => "Declared", "Found, but the conditions for loading it haven't been checked.";
        Selected => "Selected", "Expected to be used, based on the evidence so far.";
        Disabled => "Disabled", "Explicitly turned off.";
        Overridden => "Overridden", "Another source takes precedence.";
        Invalid => "Invalid", "Breaks the tool's rules for declarations.";
        Unconfirmed => "Unconfirmed", "The evidence about its conditions or sources isn't enough.";
    }
}

keys! {
    /// Predefined reasons why a declaration takes effect or doesn't. Arbitrary configuration values
    /// aren't accepted.
    Reason as "DeclarationReason" {
        DeclaredHere => "Declared here", "Declared in the current file.";
        BuiltInFirst => "Built-in first", "The tool's own item of the same name takes precedence.";
        Empty => "Empty", "The file is empty, so the tool skips it.";
        EntryPointRequired => "Entry point required", "Depends on how the tool is started.";
        HigherPriority => "Higher priority", "A source with higher priority takes precedence.";
        IgnoredCompatibilityFile => "Ignored compatibility file", "The tool's own configuration hides the compatibility file.";
        IncludedFiles => "Included files", "Comes from a file that the configuration was split into.";
        IncompleteSource => "Incomplete source", "A source it depends on couldn't be read in full.";
        InheritedConnection => "Inherited connection", "Keeps the connection declared by the other source.";
        InvalidDeclaration => "Invalid declaration", "The declaration has an invalid format.";
        InvalidSibling => "Invalid sibling", "Something loaded together with it is invalid, so the tool uses none of them.";
        LinkNotLoaded => "Link not loaded", "The tool's loader ignores the link.";
        LinkOutsideAuthorizedScope => "Link outside authorized scope", "The link leads outside the authorized scope.";
        LinkSupportUnknown => "Link support unknown", "Nothing shows whether the tool follows links here.";
        LoadingNotChecked => "Loading not checked", "The conditions for loading it haven't been checked.";
        Malformed => "Malformed file", "The file's syntax or overall structure is wrong, so it can't be parsed.";
        ManifestFilter => "Manifest filter", "A manifest decides which items are loaded.";
        Merged => "Merged", "Declarations of the same name are merged field by field.";
        MissingConnection => "Missing connection", "The connection details are missing.";
        MissingEntry => "Missing entry", "The plugin has no entry file to run.";
        MultipleHardLinks => "Multiple hard links", "The file has more than one hard link.";
        NotRead => "Not read", "Current versions of the tool don't read it.";
        OptionRequired => "Option required", "An option that the plugin requires has no value yet.";
        OtherSystem => "Other system", "Used only on other operating systems.";
        OutsideScope => "Outside scope", "Lies outside the authorized scope.";
        OverLimit => "Over limit", "Exceeds the number of items the tool loads from one place.";
        RuntimeRequired => "Runtime required", "Known only while the tool is running.";
        SwitchedOff => "Switched off", "A switch in the settings turns it off or was never turned on.";
        TooLarge => "Too large", "Exceeds the tool's size limit.";
        TrustRequired => "Trust required", "Depends on whether the project is trusted.";
        Truncated => "Truncated", "The tool reads only the beginning of the file.";
        UnsafePermissions => "Unsafe permissions", "The file's owner or write permissions don't meet the tool's requirements.";
        UnsupportedFormat => "Unsupported format", "The tool doesn't document which formats it accepts, or the result can't be reproduced here.";
    }
}

keys! {
    /// The source's level for authorization and merging.
    Scope as "DeclarationScope" {
        Compatibility => "Compatibility", "A location read for compatibility with other tools.";
        Configured => "Configured", "A location set explicitly.";
        ConfiguredWorkspace => "Configured workspace", "A workspace set explicitly.";
        DefaultWorkspace => "Default workspace", "The default workspace.";
        Managed => "Managed", "An administrator's policy.";
        Parent => "Parent", "A folder above the project.";
        Personal => "Personal", "The user's own folder.";
        Project => "Project", "The current project.";
        System => "System", "The system's configuration.";
    }
}

keys! {
    /// Native content categories declared in lexicographic order by existing key to preserve the
    /// group order when comparing items with the same name.
    Category as "DeclarationCategory" {
        AgentSettings => "Agent settings", "Settings for built-in agents.";
        Agents => "Agents", "Agents.";
        Commands => "Commands", "Commands.";
        Extensions => "Extensions", "Extensions.";
        Gateway => "Gateway", "The gateway.";
        Hooks => "Hooks", "Hooks.";
        IncludedConfiguration => "Included configuration", "Configuration split into separate files.";
        Instructions => "Instructions", "Instructions.";
        KeyboardShortcuts => "Keyboard shortcuts", "Keyboard shortcuts.";
        LanguageServers => "Language servers", "Language servers.";
        Mcp => "MCP", "MCP servers.";
        Models => "Models", "Models.";
        Permissions => "Permissions", "Permissions.";
        Plugins => "Plugins", "Plugins.";
        Providers => "Providers", "Providers.";
        Rules => "Rules", "Rules.";
        Settings => "Settings", "Settings.";
        Skills => "Skills", "Skills.";
        SystemPrompt => "System prompt", "The system prompt.";
        TerminalSettings => "Terminal settings", "Terminal settings.";
        Tools => "Tools", "Tools.";
        Workflows => "Workflows", "Workflows.";
    }
}

keys! {
    /// The relationship to content elsewhere, viewed from this declaration's perspective.
    RelationKind as "DeclarationRelationKind" {
        OverriddenBy => "Overridden by", "The declaration of the same name there takes precedence.";
        Overrides => "Overrides", "Takes precedence over the declaration of the same name there.";
        MergedWith => "Merged with", "Merged field by field with the declaration of the same name there, or keeps its connection.";
        SwitchedOffBy => "Switched off by", "The switch is there.";
        ImportedBy => "Imported by", "Declared or imported by that configuration.";
        Imports => "Imports", "Imports that file.";
        SameName => "Same name", "A declaration of the same name is there, and which one is used can't be confirmed yet.";
        DependsOn => "Depends on", "The content there can't be read in full or still needs checking, and the result depends on it.";
    }
}

/// The contents of a declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationContent"))]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum Content {
    Setting(SettingContent),
    Server(ServerContent),
    Hook(HookContent),
    /// Other configuration content, such as an instruction path, a plugin list item, or a key with
    /// a value of the wrong type.
    Value(Value),
}

/// When a hook action runs and what it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationHook"))]
#[serde(rename_all = "camelCase")]
pub struct HookContent {
    /// The event as written in the file.
    pub event: String,
    pub matcher: Option<String>,
    /// The action type as written in the file, or the tool's default type if omitted.
    pub handler: String,
    /// What the hook runs, with secrets already masked.
    pub runs: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirements: Option<HookRequirements>,
}

/// Program and environment variable names listed in the hook's front matter. The scan doesn't query
/// the local environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct HookRequirements {
    pub bins: Vec<String>,
    /// Any one program in this group suffices.
    pub any_bins: Vec<String>,
    pub env: Vec<String>,
}

/// A setting's value and its place in the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationSetting"))]
#[serde(rename_all = "camelCase")]
pub struct SettingContent {
    pub domain: ConfigDomain,
    /// The key as listed in the catalog, or empty if absent.
    pub doc_key: Option<String>,
    /// The catalog lists keys under this key but omits the key itself.
    pub documented_below: bool,
    pub topic: Option<String>,
    pub value: Value,
}

/// Connection details for an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationServer"))]
#[serde(rename_all = "camelCase")]
pub struct ServerContent {
    pub transport: Option<String>,
    /// The file omits the transport and the tool's documentation specifies a default for this
    /// syntax.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub default_transport: bool,
    pub command: Option<String>,
    pub url: Option<String>,
    pub env: Option<Value>,
    pub headers: Option<Value>,
}

/// A relationship between a declaration and content elsewhere. The detail view links to that
/// content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationRelation"))]
pub struct Relation {
    pub kind: RelationKind,
    pub file: String,
    /// The other item's ID in that file. Absent if the relationship points only to the file or the
    /// other item isn't listed.
    pub item: Option<String>,
}

/// The directory where the scan found this declaration. The list groups declarations by directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ffi", uniffi(name = "DeclarationFolder"))]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub path: String,
    pub link_to: Option<String>,
}

impl Category {
    /// Checks whether each item in this category has its own file, as skills and instructions do.
    /// Other categories use keys in configuration files.
    pub(crate) fn is_file(self) -> bool {
        match self {
            Self::Agents
            | Self::Commands
            | Self::Extensions
            | Self::Instructions
            | Self::Plugins
            | Self::Rules
            | Self::Skills
            | Self::SystemPrompt
            | Self::Tools
            | Self::Workflows => true,
            Self::AgentSettings
            | Self::Gateway
            | Self::Hooks
            | Self::IncludedConfiguration
            | Self::KeyboardShortcuts
            | Self::LanguageServers
            | Self::Mcp
            | Self::Models
            | Self::Permissions
            | Self::Providers
            | Self::Settings
            | Self::TerminalSettings => false,
        }
    }

    /// Returns the common report kind. The declaration retains its native name. Content without a
    /// separate kind appears on the settings page.
    pub(crate) fn group(self) -> KindId {
        match self {
            Self::Skills | Self::Commands => KindId::Skills,
            Self::Instructions | Self::Rules | Self::SystemPrompt => KindId::CodexInstructions,
            Self::Mcp => KindId::Mcp,
            Self::Agents => KindId::Subagents,
            Self::Hooks => KindId::Hooks,
            Self::Plugins | Self::Extensions => KindId::Plugins,
            Self::Workflows => KindId::Workflows,
            Self::LanguageServers => KindId::CodeIntelligence,
            Self::Settings
            | Self::AgentSettings
            | Self::Gateway
            | Self::IncludedConfiguration
            | Self::KeyboardShortcuts
            | Self::Models
            | Self::Permissions
            | Self::Providers
            | Self::TerminalSettings
            | Self::Tools => KindId::Settings,
        }
    }
}
