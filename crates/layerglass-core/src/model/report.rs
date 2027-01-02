//! The top level of the report lists tools, each tool's setups, and the provider that answers
//! requests for each setup.
//!
//! `scan/mod.rs` combines the `Tool` records returned by registered readers into a `Report`. See
//! `model/mod.rs` for the attributes on these types.

use serde::{Deserialize, Serialize};

use super::{FileMeta, FolderLink, Kind, KindId, Project};

/// Everything a scan finds, passed to the interface as a single report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Directories the user registered. A directory stays registered even if its configuration is
    /// temporarily unreadable, so the user can still see and remove it in Settings.
    pub registered_folders: Vec<RegisteredFolder>,
    /// Tools the scan reads, with Claude Code before Codex.
    pub tools: Vec<Tool>,
    /// Every file registered during this scan, sorted by display path. Includes items' own files,
    /// files containing items, imported and linked files, and files in folders. The interface looks
    /// up paths, line counts, and other details here by file ID.
    pub files: Vec<FileMeta>,
    /// Directories containing these files that are reached through symbolic links, sorted by path.
    pub folder_links: Vec<FolderLink>,
}

/// A manually registered configuration directory, whether or not this scan finds a tool in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct RegisteredFolder {
    /// The registration ID derived from the saved path. Removal uses the ID so the path stays in
    /// the core.
    pub id: String,
    /// The path shown to the user, with `~` for the home folder.
    pub path: String,
    /// IDs of setups found in this directory during this scan. One directory can hold configuration
    /// for two tools.
    pub setups: Vec<String>,
}

/// A stable tool ID for crossing the native interface boundary. Preferences still use strings from
/// the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(try_from = "String", into = "String")]
pub struct ToolId {
    /// An ID independent of array position. Unknown IDs must never match local resources.
    pub code: u32,
}

impl ToolId {
    /// The fixed ID used by the native Claude parser.
    #[allow(non_upper_case_globals)]
    pub const ClaudeCode: Self = Self { code: 1 };
    /// The fixed ID used by the native Codex parser.
    #[allow(non_upper_case_globals)]
    pub const Codex: Self = Self { code: 2 };
}

/// Verified installation evidence the window can show before it starts reading project components.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ToolHeading {
    pub id: ToolId,
    pub version: Option<String>,
    pub status: ToolStatus,
}

/// A tool, its version, installation status, and setups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub id: ToolId,
    /// The version read from the installation without running the tool. If it can't be read, the
    /// value is `None` and the interface omits it.
    pub version: Option<String>,
    /// Whether the scan found an installation record or configuration file, or couldn't confirm
    /// either on this Mac.
    pub status: ToolStatus,
    /// All setups for the tool, with the default location first.
    pub setups: Vec<Setup>,
}

impl Tool {
    /// Allows access to the tool page and search results when there's evidence of an installation
    /// or configuration source.
    pub fn available(&self) -> bool {
        self.status.available()
    }

    /// Includes projects and shared files for installed tools, tools with configuration
    /// directories, and tools found only in a previewed project.
    pub fn has_project_context(&self) -> bool {
        matches!(
            self.status,
            ToolStatus::Installed | ToolStatus::ConfigurationOnly | ToolStatus::ProjectOnly
        )
    }
}

/// Evidence found in the locations checked on this Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    /// The scan found installation evidence, even if the version is unknown.
    Installed,
    /// The scan found configuration content or a directory but no installation record.
    ConfigurationOnly,
    /// The scan found only Claude Code's separate global record. The user can view the file and its
    /// raw project records.
    GlobalRecordOnly,
    /// There's no standalone configuration on this Mac. Tool-specific declarations exist only in a
    /// project the user temporarily granted access to.
    ProjectOnly,
    /// The locations checked contain no installation or configuration.
    NotFound,
    /// Read restrictions at the default location prevent the scan from determining whether
    /// configuration exists.
    Unreadable,
}

impl ToolStatus {
    /// Allows the configuration page to open when there's enough evidence of an installation or
    /// configuration.
    pub(crate) fn available(self) -> bool {
        matches!(
            self,
            Self::Installed | Self::ConfigurationOnly | Self::GlobalRecordOnly
        )
    }
}

/// How the scan found a setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
// In JSON, the variant name goes in `k` alongside the variant's fields (see `model/mod.rs`).
#[serde(tag = "k", rename_all = "camelCase")]
pub enum SetupHow {
    /// The tool's default folder, such as `~/.claude` or `~/.codex`.
    Default,
    /// A shell configuration file sets a variable that relocates the tool's folder.
    Shell {
        /// The shell file, shown as a path like `~/.zshrc`.
        file: String,
        /// The variable name, either `CLAUDE_CONFIG_DIR` or `CODEX_HOME`.
        variable: String,
    },
    /// A folder the user added manually in Layerglass settings.
    Added,
}

/// One setup for a tool, including its configuration folder and everything read from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// The setup ID derived from the tool name and folder path. It stays the same across reads.
    pub id: String,
    pub how: SetupHow,
    /// The folder's display path, such as `~/.claude`.
    pub home: String,
    /// The display path of the tool's global configuration file. Claude Code uses `~/.claude.json`
    /// with the default folder and stores the file inside the folder otherwise (see
    /// <https://code.claude.com/docs/en/claude-directory>). Codex uses `config.toml` inside the
    /// folder.
    pub global: String,
    /// The provider that answers this setup's requests, or `None` if the setup's files don't
    /// identify one.
    pub provider: Option<Provider>,
    /// Why a usable summary is missing. Empty when the provider is known.
    pub provider_issue: Option<ProviderIssue>,
    /// Local login evidence independent of the selected provider. Empty when there's no reliable
    /// way to recognize a login from files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<LoginEvidence>,
    /// Kinds the scan reads, in the order used by the official documentation.
    pub kinds: Vec<Kind>,
    /// All files read for this setup and listed on the "Source files" tab.
    pub files: Vec<SetupFile>,
    pub projects: Vec<Project>,
}

/// Evidence visible in the selected configuration directory. Excludes credentials and account IDs
/// and makes no assumptions about online status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(tag = "k", rename_all = "camelCase")]
pub enum LoginEvidence {
    /// The file identifies an account or key as the login method.
    Saved {
        method: Provider,
        /// The login email address. Appears only in Overview and stays out of search, logs, and
        /// review material.
        email: Option<String>,
        /// The file containing this record.
        source: String,
    },
    /// Only the presence of a nonempty credentials file is confirmed. Its contents haven't been
    /// checked.
    CredentialsFile,
    /// The tool uses the system credential store.
    Keyring,
    /// The tool checks the system credential store first, so the file may be stale.
    Automatic,
    /// The tool uses only credentials held in the process.
    Temporary,
    /// The readable files contain no record.
    Missing,
    /// The file can't be read or parsed.
    Unreadable,
    /// The format can't be identified safely.
    Unknown,
}

impl LoginEvidence {
    /// Returns the text from the record if it looks like an email address. Otherwise, Overview
    /// shows only the login method to avoid displaying unrelated text as an account.
    pub(crate) fn email(text: Option<&str>) -> Option<String> {
        let text = text?.trim();
        let (name, host) = text.split_once('@')?;
        let plain = text.len() <= 254 && !text.chars().any(|c| c.is_whitespace() || c.is_control());
        (plain && !name.is_empty() && host.contains('.') && !host.contains('@'))
            .then(|| text.to_owned())
    }

    /// Preserves the client's existing login method summary when no separate provider is selected.
    pub(crate) fn fallback_provider(&self) -> Result<Provider, ProviderIssue> {
        match self {
            Self::Saved { method, .. } => Ok(method.clone()),
            Self::Missing => Err(ProviderIssue::NoRecord),
            Self::Unreadable => Err(ProviderIssue::Unreadable),
            _ => Err(ProviderIssue::Unknown),
        }
    }
}

/// Evidence missing from the files needed to summarize the login or provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum ProviderIssue {
    /// The files available for inspection contain no local login record.
    NoRecord,
    /// The configuration or login record can't be read or parsed.
    Unreadable,
    /// The file uses a format the app can't identify safely or doesn't yet recognize.
    Unknown,
    /// The administrator restricts providers, and the provider selected in the configuration isn't
    /// allowed.
    NotAllowed,
}

/// A file read for a setup, shown as one row in the "Source files" tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct SetupFile {
    /// The file ID used to look up metadata in `Report.files`.
    pub file: String,
    /// The kinds this file belongs to. These come from cards representing the whole file and from
    /// items defined in it. If neither applies, the kinds come from whatever reads the file, such
    /// as a hook that runs a script.
    pub kinds: Vec<KindId>,
    /// The file exists on disk but has no effect here. A skill synced from another account is one
    /// example.
    pub idle: bool,
    /// Items on this page reference the file only through Markdown links, and nothing else reads
    /// it. The tool reads it on demand. It isn't a configuration file itself, as with a document in
    /// the project's `docs/` linked from AGENTS.md. An item's own file, an imported file, or a file
    /// run by a command doesn't qualify.
    pub linked: bool,
}

/// The provider identified from settings files and account records. This lookup cannot see runtime
/// overrides supplied through the shell environment or launch arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
// In JSON, the variant name goes in `k` alongside the variant's fields (see `model/mod.rs`).
#[serde(tag = "k", rename_all = "camelCase")]
pub enum Provider {
    /// An account record on disk doesn't confirm an active login or current subscription benefits.
    AccountRecord {
        /// The last plan name the tool saved. Empty if the field is missing or its value is
        /// unrecognized.
        plan: Option<String>,
    },
    /// An API key. Claude Code checks `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, or
    /// `apiKeyHelper`. Codex checks whether the login method in `auth.json` is `apikey`.
    ApiKey,
    /// Requests go to a different address. Claude Code gets it from `ANTHROPIC_BASE_URL`. Codex
    /// uses `openai_base_url` or the selected provider's `base_url`.
    Endpoint {
        /// The hostname, or the provider ID if the Codex provider omits `base_url`.
        host: String,
    },
    /// A cloud platform. Claude Code selects one with `CLAUDE_CODE_USE_BEDROCK`, `…_VERTEX`, or
    /// `…_FOUNDRY`. Codex sets `model_provider` to `amazon-bedrock` or `gcp`.
    Cloud { cloud: Cloud },
}

/// The cloud platform in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[serde(rename_all = "camelCase")]
pub enum Cloud {
    /// Access to models through Amazon Bedrock.
    Bedrock,
    /// Vertex AI on Google Cloud.
    Vertex,
    /// Access to models through Microsoft Foundry.
    Foundry,
}
