//! Content for the sessions page. Message bodies load on demand. All text here already has secrets
//! masked.

use super::{SessionInfo, TokenUse};

/// A session in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionSummary {
    /// An ID derived from the tool, configuration directory, and tool's session ID. It stays the
    /// same across reads.
    pub id: String,
    /// The name the tool saved, or the start of the user's first message if there's no name.
    pub title: String,
    /// The folder where the session ran, with `~` for the home folder.
    pub folder: String,
    /// The start time in milliseconds since the Unix epoch.
    pub started: Option<i64>,
    /// The time of the last record in milliseconds since the Unix epoch.
    pub last_active: Option<i64>,
    /// The size of the entire record in bytes. For sessions stored in a database, this is available
    /// only after a full read.
    pub size: Option<u64>,
    /// The tool version in the record.
    pub version: Option<String>,
    /// The last model used.
    pub model: Option<String>,
    pub branch: Option<String>,
    /// The number of subagents the session started.
    pub subagents: u32,
    /// Counts available only after reading the entire record. Until then, this is `None`.
    pub counts: Option<SessionCounts>,
}

/// Counts for one session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionCounts {
    /// The number of user messages, including interjections and answers to questions.
    pub messages: u32,
    /// The number of agent operations, such as reads, edits, and commands, excluding reasoning and
    /// replies.
    pub operations: u32,
    pub failures: u32,
    pub changed_files: u32,
}

/// Who sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Speaker {
    User,
    /// A message the user sent while the agent was working.
    Interjection,
    /// The user's answer to an agent question or their reason for denying an operation.
    Answer,
    /// A message from another agent.
    Agent,
    /// Content the tool generated automatically.
    Automatic,
    /// The record doesn't identify the source.
    Unknown,
}

impl Speaker {
    /// Returns whether the message came from the user.
    pub fn is_user(self) -> bool {
        matches!(self, Self::User | Self::Interjection | Self::Answer)
    }
}

/// A turn on the timeline, consisting of a message and what the agent did before the next message.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionTurn {
    /// The turn number, starting at 0.
    pub number: u32,
    pub speaker: Speaker,
    /// The time in milliseconds since the Unix epoch.
    pub time: Option<i64>,
    /// Milliseconds from the message to the end of the last step.
    pub duration: Option<u64>,
    /// The start of the message.
    pub text: String,
    /// Message blocks for clients that bundle annotations or attachments. Plain messages display
    /// the text above directly.
    pub fragments: Vec<MessageFragment>,
    /// The message continues beyond the preview. The full text loads on expansion.
    pub shortened: bool,
    /// The start of the agent's last reply, empty if there's no reply.
    pub reply: String,
    /// The number of steps in the turn.
    pub steps: u32,
    pub tally: StepTally,
    /// Tokens used by replies in this turn, or `None` if the record omits usage.
    pub tokens: Option<TokenUse>,
}

/// Separates the user's own words from selected text and filenames attached by the client.
/// Filenames are for display only and can't be used to open files.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum MessageFragment {
    Request {
        text: String,
    },
    Annotation {
        selection: String,
        comment: String,
    },
    /// A question from the tool and the user's answer.
    Answer {
        question: String,
        text: String,
    },
    Attachment {
        name: String,
    },
    /// Text the user pasted, possibly from a web page, a log, or someone else's writing.
    Pasted {
        text: String,
    },
}

/// Counts of each kind of step in a turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StepTally {
    pub thinking: u32,
    pub replies: u32,
    pub reads: u32,
    pub searches: u32,
    pub edits: u32,
    pub commands: u32,
    pub web: u32,
    pub mcp: u32,
    pub subagents: u32,
    pub other: u32,
    pub failures: u32,
}

/// What the agent did in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum StepKind {
    Thinking,
    Reply,
    Read,
    Search,
    Edit,
    Command,
    Web,
    Mcp,
    Subagent,
    /// Another built-in tool operation, such as loading a skill.
    Other,
    /// The context filled up, so earlier content was compacted into a summary.
    Compaction,
    /// The model changed.
    ModelChange,
    /// The user interrupted the agent.
    Interruption,
    /// The model service returned an error.
    ServiceError,
    /// Hooks independent of any one operation, such as those that run at session start or end.
    /// Hooks triggered by the same event count as one step.
    Hook,
    /// A notice from the tool to the user, such as a switch to another model.
    Notice,
}

impl StepKind {
    /// Returns whether the agent acted on something external. Reasoning, replies, and changes to
    /// the session itself don't count.
    pub fn is_operation(self) -> bool {
        matches!(
            self,
            Self::Read
                | Self::Search
                | Self::Edit
                | Self::Command
                | Self::Web
                | Self::Mcp
                | Self::Subagent
                | Self::Other
        )
    }
}

/// The outcome of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum StepStatus {
    Done,
    Failed,
    /// The user, a hook, or a permission rule denied the operation.
    Denied,
    Interrupted,
    /// The record has no result yet. The step may still be running, or the session may have been
    /// interrupted.
    Unfinished,
}

/// Which steps to show on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum StepFilter {
    All,
    Thinking,
    Edits,
    Commands,
    Failures,
}

/// A step on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionStep {
    /// The step number within the entire session, starting at 0.
    pub number: u32,
    /// The number of the turn this step belongs to on the timeline.
    pub turn: u32,
    pub kind: StepKind,
    /// The tool name, such as `Bash`. Reasoning and replies have none.
    pub tool: String,
    /// The start of the command, file path, query, or body text.
    pub title: String,
    /// The time in milliseconds since the Unix epoch.
    pub time: Option<i64>,
    /// The duration in milliseconds.
    pub duration: Option<u64>,
    pub status: StepStatus,
    pub exit_code: Option<i32>,
    /// The number of lines added, or `None` if no file changed.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// The number of files changed. A single Codex edit can change several files, but the title
    /// shows only the first.
    pub files: u32,
    /// Whether expanding the step reveals any content. Reasoning may have only an encrypted record.
    pub has_content: bool,
    /// The ID used to open the subagent session started by this step.
    pub subagent: Option<String>,
    /// A revision derived from the records for this step. It changes when results or hooks are
    /// added later, telling the interface to reload the details.
    pub revision: u64,
}

/// One block of content in an expanded step.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StepPart {
    pub kind: PartKind,
    /// The file the diff applies to.
    pub file: Option<String>,
    pub text: String,
    /// Whether more content remains unread.
    pub shortened: bool,
}

/// The type of content in a block, which determines how it appears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum PartKind {
    /// Reasoning or reply text.
    Prose,
    Command,
    /// Arguments passed to other tools.
    Input,
    Output,
    /// A diff in unified format.
    Diff,
}

/// A file changed during the session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionFile {
    /// A relative path for project files. Other paths use `~` for the home folder.
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// Whether the session created the file.
    pub created: bool,
    /// Whether the file ended up deleted.
    pub deleted: bool,
    /// The steps that changed the file.
    pub steps: Vec<u32>,
}

/// A rule explicitly recorded as loaded during the session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionRule {
    /// The rule number, starting at 0, used to read the content loaded at the time.
    pub number: u32,
    pub path: String,
    /// The first load time in milliseconds since the Unix epoch.
    pub time: Option<i64>,
    /// Whether the rule matches the current contents on disk.
    pub now: RuleNow,
}

/// How the rule loaded during the session compares with the file now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum RuleNow {
    Same,
    Changed,
    Missing,
    /// The record combines several files, so it can't be compared with a single file.
    Combined,
}

/// Session details excluding individual steps.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionDetail {
    pub summary: SessionSummary,
    pub turns: Vec<SessionTurn>,
    pub files: Vec<SessionFile>,
    pub rules: Vec<SessionRule>,
    /// Subagent sessions in order of start time.
    pub subagents: Vec<SessionSummary>,
    pub info: SessionInfo,
    /// The number of unrecognized records. A tool update may change the format.
    pub unknown_records: u32,
    /// The number of incomplete lines or lines that aren't JSON.
    pub damaged_records: u32,
}

/// A turn that matches a search within a session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SessionMatch {
    pub turn: u32,
    /// Whether the user's message matches.
    pub words: bool,
    /// Matching steps, limited to the first few when there are too many.
    pub steps: Vec<SessionStep>,
}
