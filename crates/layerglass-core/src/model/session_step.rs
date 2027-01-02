//! Additional content for a timeline step, including the result in the row and the facts and
//! triggered hooks shown on expansion. All of it loads from the record on demand, with secrets
//! already masked.

use super::StepStatus;

/// The result shown below the title in a timeline row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StepPreview {
    /// The step number within the entire session.
    pub step: u32,
    /// Uses the last qualifying line for commands and the first for other operations. Prefers lines
    /// with letters, digits, or a mask, then falls back to any nonblank line. Empty if none
    /// qualify.
    pub line: String,
    /// The total number of output lines.
    pub lines: u32,
    /// The same facts shown on expansion. The interface selects which ones to show in the row.
    pub facts: Vec<StepFact>,
}

/// Content other than the body of an expanded step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StepDetails {
    pub facts: Vec<StepFact>,
    /// Hooks this operation triggered, in the order they ran.
    pub hooks: Vec<HookRun>,
}

/// A fact explicitly stated in the record. Unrecorded facts are omitted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum StepFact {
    /// The agent's description of the operation.
    Purpose { text: String },
    /// The folder where the command ran.
    Folder { path: String },
    /// The maximum run time in milliseconds.
    TimeLimit { ms: u64 },
    /// The tool stopped the operation because it exceeded the time limit.
    TimedOut,
    /// The operation continued in the background.
    Background,
    /// Whether the operation ran in a sandbox.
    Sandbox { on: bool },
    /// The output was too long, so the tool saved the full text in this file.
    SavedOutput { path: String },
    /// The tool's explanation of the exit code.
    ExitMeaning { text: String },
    /// The operation read `count` lines starting at line `first` out of `total` lines in the file.
    Lines {
        first: u32,
        count: u32,
        total: Option<u32>,
    },
    /// The number of search matches and the number of files containing them.
    Found {
        matches: Option<u32>,
        files: Option<u32>,
    },
    /// The results exceeded the limit, so the tool kept only the first part.
    Truncated,
    /// The HTTP status returned by the web page.
    Http { code: u32, text: String },
    /// The size of the retrieved content in bytes.
    Size { bytes: u64 },
    /// The MCP server used.
    Server { name: String },
    /// The type of subagent used.
    Agent { name: String },
    /// The model the subagent used or the model selected after a refusal.
    Model { name: String },
    /// The total number of tokens the subagent used.
    Tokens { count: u64 },
    /// The number of operations the subagent performed.
    Operations { count: u32 },
    /// Context token counts before and after compaction.
    Context { before: u64, after: Option<u64> },
    /// Whether the tool acted automatically or at the user's request.
    Automatic { on: bool },
    /// The retry number after a model service error and the maximum number of retries.
    Retry { attempt: u32, limit: Option<u32> },
}

/// A single run of a hook.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HookRun {
    /// The event, including the matched operation exactly as recorded when present, such as
    /// `PreToolUse:Bash`.
    pub event: String,
    /// The command that ran, empty if the record omits it.
    pub command: String,
    /// The status is `Denied` if the hook blocked the operation.
    pub status: StepStatus,
    pub exit_code: Option<i32>,
    /// The duration in milliseconds.
    pub duration: Option<u64>,
    /// The start of the output.
    pub output: String,
}
