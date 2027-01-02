//! Claude Code transcripts tell the configuration page when Claude Code was last used in a project
//! and let the sessions page display each session.
//!
//! Each transcript lives in `<configuration folder>/projects/<project>/<session>.jsonl`. Claude
//! Code automatically deletes it after `cleanupPeriodDays` (default 30 days). See "Application
//! data" in <https://code.claude.com/docs/en/claude-directory>. The undocumented naming scheme for
//! the `<project>` directory matches auto memory's scheme (see `project_folder_name` in
//! `memory/mod.rs`). The project list and last-used times come from the same transcripts.

/// Content shown when a step expands.
mod content;
/// Additional facts about an operation.
mod details;
/// Session changes and service connections.
mod events;
/// Where transcripts live and how to open them.
mod format;
/// Hook attachments and Stop summaries.
mod hooks;
/// Assistant replies, tool calls, and results.
mod operations;
/// Interprets transcripts one line at a time.
mod reader;
/// Fields used from each transcript line.
mod records;
/// Built-in tool categories and results.
mod tools;
/// Totals usage from replies and cost records.
mod usage;

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use super::memory::project_folder_name;
use crate::fs::paths;
use crate::fs::walk;
use crate::sources::text;
pub(super) use format::Transcripts;
use records::Text;
use serde::Deserialize;

/// The maximum number of transcript bytes to read to find the session's starting directory. This
/// field appears before the first message or on the same line.
const START_BYTES: u64 = 256 * 1024;

/// The maximum number of transcripts to inspect in one session directory. A session that exits
/// immediately may leave no directory in its record.
const RECENT: usize = 20;

/// Tracks last-used times separately by working directory for recognizable sessions. If a directory
/// has no recognizable sessions, supplies times only for projects already in the global file.
#[derive(Default)]
pub(super) struct Folders {
    pub opened: BTreeMap<PathBuf, Option<u64>>,
    unidentified: HashMap<String, u64>,
}

impl Folders {
    /// Falls back to the modification time of the newest top-level transcript in this directory
    /// when no session header is recognizable.
    pub(super) fn fallback(&self, dir: &Path) -> Option<u64> {
        self.unidentified.get(&project_folder_name(dir)).copied()
    }
}

/// Different working directories can share an encoding, as with two Chinese directory names of
/// equal length. Merges only by actual paths in the records.
pub(super) fn opened_folders(home: &Path) -> Folders {
    let mut folders = Folders::default();
    for folder in walk::folders_in(&home.join("projects")) {
        let Some(name) = folder.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let mut files: Vec<_> = walk::files_in(&folder, "jsonl")
            .into_iter()
            .map(|path| (paths::modified(&path), path))
            .collect();
        files.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
        let mut found = false;
        for (time, file) in files.iter().take(RECENT) {
            if let Some(dir) = first_folder(file).filter(|dir| project_folder_name(dir) == name) {
                folders.opened.entry(dir).or_insert(*time);
                found = true;
            }
        }
        if !found && let Some((Some(time), _)) = files.first() {
            folders.unidentified.insert(name.to_owned(), *time);
        }
    }
    folders
}

/// Configuration scans parse only the fields needed to verify the main session and working
/// directory.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header<'a> {
    #[serde(rename = "type", borrow)]
    kind: Text<'a>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(borrow)]
    session_id: Option<Text<'a>>,
    #[serde(borrow)]
    cwd: Text<'a>,
}

/// Reads only as far as the main session's working directory. The verified prefix remains usable
/// even if the transcript grows during the read.
fn first_folder(transcript: &Path) -> Option<PathBuf> {
    let id = transcript.file_stem()?.to_str()?;
    let (file, _) = text::opened(transcript).ok()?;
    let mut input = BufReader::new(file.take(START_BYTES));
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line).ok()? != 0 {
        if let Ok(row) = serde_json::from_slice::<Header>(&line)
            && !row.is_sidechain
            && reader::is_message(row.kind.as_ref())
            && row.session_id.is_none_or(|written| written.as_ref() == id)
            && Path::new(row.cwd.as_ref()).is_absolute()
        {
            return Some(PathBuf::from(row.cwd.as_ref()));
        }
        line.clear();
    }
    None
}
