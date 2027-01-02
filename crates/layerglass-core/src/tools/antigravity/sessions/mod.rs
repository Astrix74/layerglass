//! Antigravity CLI uses a summary database to link working directories, subagents, and JSONL
//! records. See <https://antigravity.google/docs/hooks/> and
//! <https://github.com/google-antigravity/antigravity-cli/blob/d7c413c43d8e5c2f995c7e4181aa473fb46fc652/CHANGELOG.md>.

/// Parses records of individual steps.
mod reader;
/// Commands, edits, questions, and answers.
pub(super) mod tools;

use crate::fs::paths;
use crate::model::{PartKind, StepKind};
use crate::sessions::{
    Candidate, Decoder, Locations, Part, Resume, SessionFormat, Step, message::string,
};
use rusqlite::Connection;
use serde_json::Value;
use std::path::Path;

/// Prefers untruncated logs and never merges two transcripts of the same session.
pub(super) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Uses the summary database only to discover files. Opens transcripts and resumes reading at
    /// byte offsets in the JSONL files.
    fn find(&self, home: &Path, _: &crate::Roots) -> Locations {
        let path = home.join("conversation_summaries.db");
        Locations {
            catalog: (!paths::missing(&path)).then_some((path, catalog)),
            ..Default::default()
        }
    }

    /// Builds the Antigravity CLI resume command from the session ID. See
    /// <https://antigravity.google/docs/cli/commands/resume>.
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "agy --conversation",
            id: &found.id,
            home: None,
        }
    }

    /// A subagent gets its task from the agent that launched it.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(reader::Reader {
            child,
            ..Default::default()
        })
    }

    /// A single reply can include reasoning, text, and several tool calls. Finds the arguments for
    /// this call in the planning step.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        tools::details(step, call, result, related)
    }

    /// Reads the content at the positions in the index.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
        let Ok(row) = serde_json::from_str::<Value>(call) else {
            return vec![];
        };
        if step.kind.is_operation() {
            let result = result.and_then(|value| serde_json::from_str::<Value>(value).ok());
            return tools::parts(&row, result.as_ref(), step);
        }
        let value = match step.kind {
            StepKind::Thinking => string(&row["thinking"]),
            StepKind::ServiceError => string(&row["error"]),
            _ => string(&row["content"]),
        };
        Part::text(PartKind::Prose, value).into_iter().collect()
    }

    /// Strips the user request tags around the input and removes the accompanying environment
    /// details.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        let row: Value = serde_json::from_str(line).ok()?;
        Some(reader::words(&row).to_owned())
    }

    /// The log doesn't include the text of each rule loaded.
    fn rule(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// Builds the session directory from a validated conversation ID. Uses fixed transcript filenames
/// so database paths can't redirect the read.
fn catalog(db: &Connection, home: &Path) -> rusqlite::Result<Vec<Candidate>> {
    let mut result = Vec::new();
    let mut query = db.prepare(
        "SELECT conversation_id, title, workspace_uris, parent_conversation_id
        FROM conversation_summaries",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            continue;
        }
        let directory = home.join("brain").join(&id).join(".system_generated/logs");
        let full = directory.join("transcript_full.jsonl");
        let path = if paths::missing(&full) {
            directory.join("transcript.jsonl")
        } else {
            full
        };
        let uris: Option<String> = row.get(2)?;
        let folder = uris
            .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
            .and_then(|list| list.iter().find_map(|s| folder(s)));
        let parent: Option<String> = row.get(3)?;
        let title: Option<String> = row.get(1)?;
        result.push(Candidate {
            id,
            folder,
            parent: parent.filter(|s| !s.is_empty()),
            path,
            title: title.filter(|s| !s.is_empty()),
            ..Default::default()
        });
    }
    Ok(result)
}

/// Accepts only local file URIs for workspaces. Rejects network hosts and escaped path separators.
fn folder(uri: &str) -> Option<String> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let mut bytes = path.strip_prefix('/')?.split(['?', '#']).next()?.bytes();
    let mut decoded = vec![b'/'];
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digits = [bytes.next()?, bytes.next()?];
            let value = u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?;
            if matches!(value, b'/' | 0) {
                return None;
            }
            decoded.push(value);
        } else {
            decoded.push(byte)
        }
    }
    String::from_utf8(decoded).ok()
}
