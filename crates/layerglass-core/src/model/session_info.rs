//! Session-wide information about the runtime environment, usage, and the skills, servers,
//! subagents, and hooks used.

use super::StepTally;

/// Contents of the "Session info" tab. Missing data is `None` or an empty list, and the interface
/// omits the corresponding item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionInfo {
    /// The tool's own session ID.
    pub native_id: String,
    /// The configuration directory containing the session, with `~` for the home folder.
    pub home: String,
    /// The command to resume the session in a terminal, or `None` for subagent sessions or when the
    /// terminal client isn't installed.
    pub resume: Option<String>,
    /// Where the session opened, as recorded, such as `cli`, `vscode`, or `Codex Desktop`.
    pub opened_from: Option<String>,
    /// Models in order of first use.
    pub models: Vec<ModelUse>,
    /// The service providing the model, as recorded.
    pub provider: Option<String>,
    /// Reasoning effort levels in order of first use.
    pub efforts: Vec<String>,
    /// Permission modes in order of first use.
    pub permissions: Vec<String>,
    /// The Git commit at session start.
    pub commit: Option<String>,
    /// The Git remote URL with the username and password removed.
    pub repository: Option<String>,
    /// URLs of pull requests associated with the session.
    pub links: Vec<String>,
    pub tokens: Option<TokenUse>,
    /// Context usage for the most recent request.
    pub context: Option<ContextUse>,
    /// The cost calculated by the tool in millionths of a US dollar.
    pub cost: Option<u64>,
    /// Milliseconds the agent spent working, excluding time spent waiting for the user.
    pub working: Option<u64>,
    /// Counts of each kind of step across the session.
    pub tally: StepTally,
    /// The number of times the user interrupted the agent.
    pub interruptions: u32,
    /// The number of context compactions.
    pub compactions: u32,
    /// The number of model service errors.
    pub service_errors: u32,
    pub added: u32,
    pub removed: u32,
    /// Skills, MCP servers, subagents, and hooks used in the session, most frequently used first
    /// within each kind.
    pub used: Vec<UsedItem>,
    /// MCP servers the session couldn't use.
    pub servers: Vec<ServerProblem>,
}

/// A model used during the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ModelUse {
    pub name: String,
    /// Token usage, available only when the record attributes it to a specific model.
    pub tokens: Option<TokenUse>,
}

/// Tokens used by a session, excluding subagent sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct TokenUse {
    /// Input tokens that missed the cache, including those written to it.
    pub input: u64,
    /// Input tokens read from the cache.
    pub cached: u64,
    pub output: u64,
    /// Output tokens used for reasoning, or `None` if the tool doesn't record them separately.
    pub thinking: Option<u64>,
}

/// The number of tokens occupying the context window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ContextUse {
    pub used: u64,
    /// The model's limit, available only when the record specifies it.
    pub limit: Option<u64>,
}

/// A configuration item used during the session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct UsedItem {
    pub kind: UsedKind,
    /// The skill, server, or subagent name. Hooks use the event and command.
    pub name: String,
    pub count: u32,
    /// The number of uses that failed.
    pub failures: u32,
}

/// The kind of configuration item used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum UsedKind {
    Skill,
    McpServer,
    Subagent,
    Hook,
}

/// An MCP server the session couldn't use.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ServerProblem {
    pub name: String,
    /// Whether the server requires sign-in first. A false value means the connection failed.
    pub needs_sign_in: bool,
    /// The reason the tool recorded, empty if none.
    pub detail: String,
}
