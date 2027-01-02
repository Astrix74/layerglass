//! Describes how to run a task with a tool, including where to find the program, how to build
//! arguments, and how to interpret output.
//!
//! Each tool implements [`AgentCommand`] in its own `tools/<tool>/agent.rs` and returns only data.
//! `layerglass-review` starts the program, delivers instructions, and enforces time limits without
//! knowing about individual tools.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::model::{FailureReason, StepKind, ToolId};

/// The first line of every instruction Layerglass sends. If a session's first message starts with
/// this line, Layerglass omits the session from the list and never reviews it again.
pub const MARKER: &str = "[Layerglass task]";

/// The task's purpose determines which permissions the tool gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// Only reads and searches. Responds in JSON.
    Review,
    /// Edits files without committing or pushing.
    Change,
}

/// A single task assigned to a tool.
#[derive(Debug, Clone, Copy)]
pub struct Task<'a> {
    pub kind: TaskKind,
    /// The working directory for the task.
    pub folder: &'a Path,
    /// Additional directories outside the working directory. The tool can read them during reviews
    /// and write to them when making changes.
    pub also: &'a [PathBuf],
}

/// One command-line argument. The runner supplies instructions and formatting requirements and
/// removes temporary files after the run. Review instructions end with the JSON Schema. For tools
/// with a dedicated argument, the runner also passes it through `Schema` or `SchemaFile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    Text(OsString),
    /// The full instructions. Used only for tools that can't read instructions from standard input.
    /// The instructions are visible in the process list.
    Prompt,
    /// The full JSON Schema the response must satisfy.
    Schema,
    /// A temporary file containing the JSON Schema.
    SchemaFile,
    /// A temporary file whose contents come from the tool module, such as a read-only agent
    /// definition. `name` includes the file extension.
    File {
        name: &'static str,
        text: String,
    },
}

impl From<&str> for Argument {
    /// Creates a fixed argument that needs no substitution by the runner.
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

/// The parameters for starting one task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    pub arguments: Vec<Argument>,
    /// Variables the runner removes from the login shell's environment first so they can't change
    /// the selected setup.
    pub remove_environment: Vec<&'static str>,
    /// Environment variables the tool needs, such as the selected configuration directory.
    pub environment: Vec<(&'static str, OsString)>,
    /// Whether the runner sends instructions through standard input. If false, standard input is
    /// empty.
    pub prompt_on_stdin: bool,
}

/// An action the tool is performing, shown in the progress display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub kind: StepKind,
    /// A file, query, or command with secrets still unmasked.
    pub title: String,
    /// Files edited in this step. Relative paths start at the working directory. Each step reports
    /// its edits because the task may stop partway through.
    pub edited: Vec<PathBuf>,
}

/// The response from a task that finished normally.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// The final response. For a review, this is JSON text that the tool may surround with other
    /// text.
    pub text: String,
}

/// The reason a task didn't finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFailure {
    pub reason: FailureReason,
    /// The tool's own explanation with secrets still unmasked. Empty if none was provided.
    pub detail: String,
}

/// Splits an error message on whitespace, ignoring quotes and parentheses around commands and
/// punctuation at the end of a sentence.
fn diagnostic_words(message: &str) -> impl Iterator<Item = &str> {
    message.split_whitespace().map(|word| {
        word.trim_start_matches(['"', '\'', '`', '(', '[', '“', '‘'])
            .trim_end_matches([
                '"', '\'', '`', ')', ']', '”', '’', '.', ',', ':', '!', '。', '，',
            ])
    })
}

/// Checks a lowercased message for references to usage or request rate limits.
pub(crate) fn mentions_limit(message: &str) -> bool {
    [
        "rate limit",
        "429 too many",
        "resource_exhausted",
        "rate_limit",
        "usage limit",
        "usage_limit",
        "quota",
        "too many requests",
        "limit reached",
        "hit your limit",
        "credit balance is too low",
    ]
    .iter()
    .any(|term| message.contains(term))
}

impl RunFailure {
    /// Identifies sign-in and quota issues from the tool's own error description when it provides
    /// no machine-readable error code.
    pub(crate) fn reported(detail: &str) -> Self {
        let message = detail.to_ascii_lowercase();
        let mentions = |terms: &[&str]| terms.iter().any(|term| message.contains(term));
        let login_command = diagnostic_words(&message).any(|word| word == "/login");
        let reason = if login_command
            || mentions(&[
                "not logged in",
                "no model configured",
                "no credentials",
                "unauthenticated",
                "authentication required",
                "not signed in",
                "please sign in",
                "please log in",
                "login required",
                "login to",
                "authentication failed",
                "authentication_error",
                "invalid api key",
                "invalid_api_key",
                "invalid x-api-key",
                "401 unauthorized",
                "unauthorized (401)",
                "token has expired",
                "refresh token",
            ]) {
            FailureReason::SignedOut
        } else if mentions_limit(&message) {
            FailureReason::LimitReached
        } else {
            FailureReason::Other
        };
        Self {
            reason,
            detail: detail.to_owned(),
        }
    }

    /// For an incomplete response, uses the last recognized error on stderr, falling back to the
    /// last nonempty line.
    pub(crate) fn incomplete(exit: Option<i32>, errors: &str) -> Self {
        Self::incomplete_with(exit, errors, Self::reported)
    }

    /// Checks standard error line by line from the end, giving priority to failure reasons the tool
    /// adapter recognizes.
    pub(crate) fn incomplete_with(
        exit: Option<i32>,
        errors: &str,
        classify: fn(&str) -> Self,
    ) -> Self {
        if let Some(cause) = errors
            .lines()
            .rev()
            .map(classify)
            .find(|e| e.reason != FailureReason::Other)
        {
            return cause;
        }
        let last = errors
            .lines()
            .rev()
            .find(|s| !s.trim().is_empty())
            .unwrap_or_default();
        let mut failure = classify(last);
        if exit == Some(0) && failure.reason == FailureReason::Other {
            failure.reason = FailureReason::Unreadable;
        } else if last.is_empty() {
            failure.detail = match exit {
                Some(code) => format!("exit status {code}"),
                None => "terminated by signal".into(),
            };
        }
        failure
    }
}

/// Reads standard output from one run line by line.
pub trait OutputReader: Send {
    /// Reads one line and returns the action if the line indicates that the tool started one.
    fn line(&mut self, line: &str) -> Option<Progress>;

    /// Checks the response after the program exits. `exit` is the exit code or `None` if a signal
    /// terminated the process. `errors` is the tail of standard error. The response itself matters
    /// because a tool can exit with 0 even when the user isn't signed in or has exhausted the
    /// quota.
    fn finish(self: Box<Self>, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure>;
}

/// The runner displays sign-in instructions only. It never signs in for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum LoginMethod {
    /// The user runs the command in a terminal.
    Terminal { command: String },
    /// The user signs in through the tool's app.
    OpenApp,
}

/// A temporary home folder with configuration for this run only, used by tools that need to
/// separate runtime configuration from model data.
pub struct PrivateHome {
    /// The file name relative to the temporary home folder, fixed by the adapter.
    pub settings: &'static str,
    pub text: &'static str,
    /// Variables pointing back to the selected installation and existing model data.
    pub environment: Vec<(&'static str, OsString)>,
}

/// The command for one run of a tool.
pub trait AgentCommand: Sync {
    /// Directs users to sign in through the app when its bundled CLI may be missing from the
    /// terminal's search path.
    fn login(&self) -> LoginMethod {
        LoginMethod::OpenApp
    }

    /// Determines the model data location for this run from the selected program and configuration
    /// directory when runtime configuration needs isolation.
    fn private_home(&self, _program: &Path, _home: &Path) -> Option<PrivateHome> {
        None
    }

    /// Finds a command-line program that can run in the background. `client` is the verified
    /// installation target, which may be an app bundle, npm package, version directory, or the
    /// executable itself. Returns `None` for desktop apps without a CLI.
    fn program(&self, client: &Path) -> Option<PathBuf>;

    /// Builds launch parameters for `task`. `home` is the configuration directory, or `None` for
    /// the default location. In that case the runner leaves the configuration directory variable
    /// unset because setting it makes some tools use a different login record. `servers` lists MCP
    /// servers to disable individually. Tools that can disable all servers at once may ignore it.
    fn launch(&self, task: &Task<'_>, home: Option<&Path>, servers: &[String]) -> Launch;

    /// Adds the script path and environment variables from the same installation bundle when
    /// running a script with the app's bundled runtime.
    fn configure_runtime(&self, _program: &Path, _launch: &mut Launch) {}

    /// Passes instructions directly to standard input by default. Tools that use a message protocol
    /// wrap the instructions here.
    fn encode_prompt<'a>(&self, prompt: &'a str) -> std::borrow::Cow<'a, str> {
        prompt.into()
    }

    /// Creates a new output reader for each run.
    fn reader(&self, kind: TaskKind) -> Box<dyn OutputReader>;
}

/// A tool that can run with a given setup. [`crate::Scan::agent`] looks it up by ID from the
/// report.
#[derive(Clone)]
pub struct Agent {
    pub tool: ToolId,
    pub program: PathBuf,
    /// The configuration directory for this setup.
    pub home: PathBuf,
    /// Whether the configuration directory is in the tool's default location.
    pub default_home: bool,
    /// Personal locations outside the configuration directory, written as
    /// `~/.agents/skills/<name>/SKILL.md`. Lists only locations whose top-level directory already
    /// exists.
    pub places: Vec<&'static str>,
    /// Names of non-plugin MCP servers in effect within this run's scope.
    pub servers: Vec<String>,
    pub command: &'static dyn AgentCommand,
}

/// Existing rules, skills, and hooks in a scope. Layerglass tells the tool about items in personal
/// directories the tool lacks permission to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub rules: Vec<KnownRule>,
    pub helpers: Vec<KnownHelper>,
}

impl Known {
    /// Combines content read for multiple projects, each supplied with its project ID first.
    /// Identical personal content across all projects appears once and is marked as applying to
    /// all. If some projects disable it or a plugin is enabled in only one project, lists the
    /// distinct cases separately with the relevant project IDs.
    pub fn across(parts: Vec<(String, Known)>) -> Known {
        let (mut rules, mut helpers) = (Vec::new(), Vec::new());
        for (project, known) in parts {
            rules.push((project.clone(), known.rules));
            helpers.push((project, known.helpers));
        }
        Known {
            rules: shared(rules, |rule| &mut rule.projects),
            helpers: shared(helpers, |helper| &mut helper.projects),
        }
    }
}

/// Finds identical items across projects. `projects` extracts the projects an item belongs to.
/// Personal items have an empty project list when reading a single project.
fn shared<T: PartialEq>(
    parts: Vec<(String, Vec<T>)>,
    projects: impl Fn(&mut T) -> &mut Vec<String>,
) -> Vec<T> {
    let all = parts.len();
    let mut found: Vec<(T, Vec<String>)> = Vec::new();
    for (project, entries) in parts {
        for entry in entries {
            match found.iter_mut().find(|(other, _)| *other == entry) {
                Some((_, seen)) if seen.last() == Some(&project) => {}
                Some((_, seen)) => seen.push(project.clone()),
                None => found.push((entry, vec![project.clone()])),
            }
        }
    }
    let merged = found.into_iter().map(|(mut entry, seen)| {
        let own = projects(&mut entry);
        if own.is_empty() && seen.len() < all {
            *own = seen;
        }
        entry
    });
    merged.collect()
}

/// A skill, command, or hook identified by what it is and where it lives, without its full text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownHelper {
    /// Either `skill`, `command`, or `hook`.
    pub kind: &'static str,
    /// Hooks have no name, so this describes when they run, such as `PreToolUse: Bash`.
    pub name: String,
    /// The display path in the same format as [`KnownRule::shown`].
    pub shown: String,
    /// IDs of the projects where this description applies. An empty list means it's the same for
    /// all projects.
    pub projects: Vec<String>,
    /// Whether the current configuration makes this available. `None` means the answer is unknown.
    pub loads: Option<bool>,
    /// The skill's stated purpose or what the hook runs. Commands list only the program and script
    /// paths, with secrets masked.
    pub about: Option<String>,
}

/// A rule and its expected load status in a given scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownRule {
    pub path: PathBuf,
    /// The display path. The home folder appears as `~` and paths inside a project are relative to
    /// it.
    pub shown: String,
    /// IDs of the projects where this description applies. An empty list means it's the same for
    /// all projects.
    pub projects: Vec<String>,
    /// Whether the configuration module expects the rule to load. `None` means it can't tell.
    pub loads: Option<bool>,
    /// Why the rule doesn't load or loads only under certain conditions, such as a directory
    /// restriction.
    pub note: Option<String>,
    /// The contents with secrets masked.
    pub text: String,
}

/// Stores the final response and any failure the tool explicitly reports for one task. Returns the
/// response only if both the process and the task succeed.
#[derive(Default)]
pub(crate) struct Outcome {
    pub(crate) text: Option<String>,
    pub(crate) failure: Option<RunFailure>,
}

impl Outcome {
    /// Discards interrupted, missing, or blank responses so an interim explanation can't be
    /// mistaken for a completed change.
    pub(crate) fn finish(self, exit: Option<i32>, errors: &str) -> Result<Answer, RunFailure> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        if exit == Some(0)
            && let Some(text) = self.text.filter(|s| !s.trim().is_empty())
        {
            return Ok(Answer { text });
        }
        Err(RunFailure::incomplete(exit, errors))
    }
}

impl Progress {
    /// Adds a file operation or search to the progress list. Edit targets also go into the change
    /// record.
    pub(crate) fn operation(kind: StepKind, title: &str) -> Self {
        let edited = (kind == StepKind::Edit && !title.is_empty())
            .then(|| PathBuf::from(title))
            .into_iter()
            .collect();
        Self {
            kind,
            title: title.to_owned(),
            edited,
        }
    }
}
