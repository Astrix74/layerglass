//! Shared session reader for all tools. Finds session files, streams through them once to record
//! each step's location, and reads the full text at that location on expansion.
//!
//! Each tool implements [`SessionFormat`] in its own directory to specify where records live and
//! what each line means. This module opens files, groups and counts records, resumes reading,
//! removes duplicates, and masks secrets. Configuration scans use the same database copy mechanism
//! and query only project records.

/// How to display commands that touch credential files.
pub(crate) mod command;
/// Checks databases against the current mount table and uses copies provided by the app.
pub(crate) mod database;
/// Different clients can send the same selections, annotations, and attachments together to the
/// tool.
mod envelope;
/// Takes short excerpts and handles unified diffs.
pub(crate) mod excerpt;
/// Facts available directly from different kinds of records.
pub(crate) mod facts;
/// Indexes message and step excerpts, source locations, changed files, and loaded rules.
pub(crate) mod index;
/// Reads line by line and records each line's location.
mod lines;
/// Lists sessions in a configuration directory.
mod list;
/// Fields that tools share in structured messages, actions, and usage.
pub(crate) mod message;
/// An open session.
mod open;
/// Commands for resuming sessions in a terminal.
mod resume;
/// Identifies the speaker from the text.
pub(crate) mod speaker;
/// Timestamps in records.
pub(crate) mod time;
/// Summarizes work time, configuration, and usage by step and group.
pub(crate) mod usage;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::model::{PartKind, StepDetails};
pub use database::{SessionCloner, SessionError};
pub(crate) use index::{Index, Span, Step};
pub(crate) use list::Library;
pub use list::SessionList;
pub use open::Session;
pub(crate) use resume::{Place, Resume};

/// A session log found in a configuration directory.
#[derive(Default)]
pub(crate) struct Candidate {
    /// The tool's own session ID.
    pub id: String,
    pub path: PathBuf,
    /// The folder where the session ran. Set to `None` if determining it requires reading the body.
    pub folder: Option<String>,
    /// The parent session ID for a subagent.
    pub parent: Option<String>,
    /// The name the tool stores separately. For a subagent, this is the task description.
    pub title: Option<String>,
    /// The subagent's short ID within a session.
    pub reference: Option<String>,
    /// Some tools store the client and last activity time separately in a catalog.
    pub client: Option<String>,
    pub updated: Option<i64>,
    /// The record header seen by the list. Subagents have no separate listing, so their headers are
    /// saved after the first read.
    pub header: OnceLock<Header>,
    /// Some tools store the ID and working directory outside the body. Both need to be checked
    /// again when opening a session or resuming a read.
    pub confirm: Option<Confirmation>,
}

/// Verifies the separately stored session identity without retaining a file or database copy.
pub(crate) type Confirmation = Arc<dyn Fn(&Candidate) -> Result<(), SessionError> + Send + Sync>;

/// Sometimes the ID appears only in the filename. Within the same list, identity information from
/// the record must stay present and unchanged.
pub(crate) struct Header {
    has_id: bool,
    folder: Option<String>,
}

impl Candidate {
    /// Checks against the ID and directory found during discovery, then against the first session
    /// header read.
    fn matches(&self, index: &Index) -> bool {
        let id = &index.info.native_id;
        let has_id = !id.is_empty();
        if (has_id && id != &self.id)
            || matches!((&self.folder, &index.folder), (Some(listed), Some(actual)) if listed != actual)
        {
            return false;
        }
        let header = self.header.get_or_init(|| Header {
            has_id,
            folder: index.folder.clone(),
        });
        (!header.has_id || has_id) && header.folder == index.folder
    }
}

/// Some tools store only the project-to-session mapping in the database and save the body in a
/// separate file.
type Catalog = fn(&rusqlite::Connection, &Path) -> rusqlite::Result<Vec<Candidate>>;

/// Log files and databases found by the tool. The list opens just one copy of each database.
#[derive(Default)]
pub(crate) struct Locations {
    pub files: Vec<Candidate>,
    pub catalog: Option<(PathBuf, Catalog)>,
    pub databases: Vec<(PathBuf, &'static dyn database::Database)>,
}

/// A tool's session record format. The decoder works independently of how records are stored.
pub(crate) trait SessionFormat: Sync {
    /// Lists all sessions saved under the configuration at `home`, including subagent sessions.
    fn find(&self, home: &Path, roots: &crate::Roots) -> Locations;

    /// Creates a decoder that reads from the beginning. The `child` flag indicates a subagent
    /// session.
    fn decoder(&self, child: bool) -> Box<dyn Decoder>;

    /// The command for resuming a session by ID.
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a>;

    /// Some tools record a rename on a separate line. The list looks for it only at the end of the
    /// log.
    fn saved_title(&self, _line: &str) -> Option<String> {
        None
    }

    /// Retrieves a step's body from the log when the user expands it. The `call` line starts the
    /// step and the `result` line contains its result.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part>;

    /// Details shown alongside the body of an expanded step include the runtime environment,
    /// limits, result counts, and triggered hooks. The `related` records cover associated results
    /// and hooks. The caller masks secrets in the text.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> StepDetails;

    /// Reads the full message from the corresponding block in the record.
    fn words(&self, line: &str, block: usize) -> Option<String>;

    /// Extracts the rule loaded from `path` in this record, including reloads.
    fn rule(&self, line: &str, path: &str) -> Option<String>;
}

/// Decodes records line by line. Retains context so it can resume when the file grows.
pub(crate) trait Decoder: Send {
    /// Reads one line and adds its messages, steps, and results to `index`.
    fn line(&mut self, line: &str, at: Span, index: &mut Index);
}

/// Part of a step's body before masking secrets.
pub(crate) struct Part {
    pub kind: PartKind,
    /// The file this diff belongs to.
    pub file: Option<String>,
    /// The file before the rename. If it held credentials, the diff includes data from that file.
    pub renamed_from: Option<String>,
    pub text: String,
    /// The tool truncated the text when recording it, so even the full view can't recover the rest.
    pub shortened: bool,
}

impl Part {
    /// A diff for one file. The path after a rename is `target`, which matches `source` if the file
    /// kept its name.
    pub(crate) fn of_file(kind: PartKind, source: &str, target: &str, text: String) -> Self {
        Self {
            kind,
            file: Some(target.to_owned()),
            renamed_from: (source != target).then(|| source.to_owned()),
            text,
            shortened: false,
        }
    }

    /// If a filename is present, indicates whether the current or previous name identifies a
    /// credential file.
    pub(crate) fn holds_credentials(&self) -> Option<bool> {
        let file = self.file.as_deref()?;
        let mut paths = [Some(file), self.renamed_from.as_deref()]
            .into_iter()
            .flatten();
        Some(paths.any(|path| crate::sources::text::sensitive(std::path::Path::new(path))))
    }

    /// Creates a text part without a filename. Skips empty text.
    pub(crate) fn text(kind: PartKind, text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        (!text.trim().is_empty()).then_some(Self {
            kind,
            file: None,
            renamed_from: None,
            text,
            shortened: false,
        })
    }
}
