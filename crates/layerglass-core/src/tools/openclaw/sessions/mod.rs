//! Each OpenClaw agent has its own database. Layerglass reads only sessions stored by the local
//! Gateway and never connects to remote services.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/docs/concepts/session.md>

/// Agent databases and compressed events.
mod database;
/// Sections and line counts for patches spanning multiple files.
mod patch;
/// Record sources, usage, and session changes.
mod reader;
/// Tool calls and results.
mod tools;

use crate::fs::{paths, walk};
use crate::model::{PartKind, StepKind};
use crate::sessions::{
    Candidate, Decoder, Locations, Part, Resume, SessionFormat, Step, message::string,
};
use serde_json::Value;
use std::path::Path;

/// Links records across agents by session ID in the list.
pub(super) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Lists standard databases in existing agent directories.
    fn find(&self, home: &Path, _: &crate::Roots) -> Locations {
        let mut found = Locations::default();
        for agent in walk::folders_in(&home.join("agents")) {
            let path = agent.join("agent/openclaw-agent.sqlite");
            if !paths::missing(&path) {
                found.databases.push((path, &database::Store))
            }
        }
        found
    }

    /// Resumes by session key. The Gateway must already be running.
    /// <https://docs.openclaw.ai/cli/resume>
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "openclaw resume",
            id: found.reference.as_ref().unwrap_or(&found.id),
            home: Some(super::places::STATE),
        }
    }

    /// Tasks delegated to subagents come from the main session.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(reader::Reader {
            child,
            ..Default::default()
        })
    }

    /// Reads runtime details from tool arguments and the corresponding results.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        tools::details(step, call, result, related)
    }

    /// Retrieves thinking, replies and call arguments by content block index.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
        let Ok(row) = serde_json::from_str::<Value>(call) else {
            return vec![];
        };
        let msg = &row["message"];
        let block = &msg["content"][step.block];
        if step.kind.is_operation() {
            let result = result.and_then(|line| serde_json::from_str::<Value>(line).ok());
            return tools::parts(block, result.as_ref().map(|r| &r["message"]), step);
        }
        let body = match step.kind {
            StepKind::Reply => string(&block["text"]),
            StepKind::Thinking => string(&block["thinking"]),
            StepKind::Compaction => string(&row["summary"]),
            _ => string(&msg["errorMessage"]),
        };
        Part::text(PartKind::Prose, body).into_iter().collect()
    }

    /// Keeps user messages separate from answers to the question tool.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        let row: Value = serde_json::from_str(line).ok()?;
        Some(reader::words(&row))
    }

    /// The system prompt report lists injected files but omits the contents they had at the time.
    fn rule(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}
