//! Reads Claude Code transcripts. Each session lives in `projects/<project>/<session ID>.jsonl`.
//! Subagent transcripts live in `subagents/` under a directory named after the session, with task
//! descriptions in adjacent `.meta.json` files. The documentation describes this as an internal
//! format that can change between versions
//! (<https://code.claude.com/docs/en/sessions#where-transcripts-are-stored>). The fields below were
//! checked against records from 2.1.300 through 2.1.358.

use std::path::Path;

use serde::Deserialize;

use super::content;
use super::reader::{Reader, denied, refusal, said};
use super::records::{Attachment, Message, Row, blocks, plain};
use crate::fs::walk;
use crate::sessions::{Candidate, Decoder, Part, Resume, SessionFormat, Step};
use crate::sources::text;

/// The maximum number of bytes to read from a subagent's `.meta.json` file.
const META_BYTES: usize = 64 * 1024;

/// The Claude Code transcript format.
pub(crate) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Lists main transcript files and their subagent files.
    fn find(&self, home: &Path, _: &crate::Roots) -> crate::sessions::Locations {
        let mut out = Vec::new();
        for project in walk::folders_in(&home.join("projects")) {
            for path in walk::files_in(&project, "jsonl") {
                let Some(id) = stem(&path) else { continue };
                let agents = project.join(&id).join("subagents");
                out.extend(
                    walk::files_in(&agents, "jsonl")
                        .into_iter()
                        .filter_map(|path| {
                            let name = stem(&path)?;
                            Some(Candidate {
                                id: name.strip_prefix("agent-")?.to_owned(),
                                folder: None,
                                parent: Some(id.clone()),
                                title: description(&path),
                                path,
                                ..Default::default()
                            })
                        }),
                );
                out.push(Candidate {
                    id,
                    path,
                    folder: None,
                    parent: None,
                    ..Default::default()
                });
            }
        }
        crate::sessions::Locations {
            files: out,
            ..Default::default()
        }
    }

    /// Builds the Claude Code resume command from the session ID. See
    /// <https://code.claude.com/docs/en/sessions#resume-a-session>.
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "claude --resume",
            id: &found.id,
            home: Some(super::super::CONFIG_DIR_VARIABLE),
        }
    }

    /// Chooses how to decode the transcript based on whether it belongs to a subagent.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(Reader {
            child,
            ..Reader::default()
        })
    }

    /// Uses the last naming record for the session title the user chose.
    fn saved_title(&self, line: &str) -> Option<String> {
        if !line.contains("custom-title") {
            return None;
        }
        let row: Row = serde_json::from_str(line).ok()?;
        (row.kind.as_ref() == "custom-title").then_some(row.custom_title)?
    }

    /// Combines the call, return value, and related records into step details.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        super::details::details(step, call, result, related)
    }

    /// Reads the call's content and result.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
        content::parts(step, call, result)
    }

    /// Extracts the user's words from messages, queued input, or tool replies.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        let row: Row = serde_json::from_str(line).ok()?;
        if let Some(attachment) = row.attachment {
            let queued: Attachment = serde_json::from_str(attachment.get()).ok()?;
            return Some(said(&plain(queued.prompt?)).into_owned());
        }
        let message: Message = serde_json::from_str(row.message?.get()).ok()?;
        let content = message.content?;
        if let Some(answer) = blocks(content)
            .iter()
            .find(|block| block.kind.as_ref() == "tool_result")
        {
            let text = answer.content.map(plain).unwrap_or_default();
            return if denied(&row, &text) {
                refusal(&text)
            } else {
                content::answers(row.tool_use_result)
            };
        }
        Some(said(&plain(content)).into_owned())
    }

    /// Uses the path to retrieve the rule text loaded during the session.
    fn rule(&self, line: &str, path: &str) -> Option<String> {
        let row: Row = serde_json::from_str(line).ok()?;
        let loaded: Attachment = serde_json::from_str(row.attachment?.get()).ok()?;
        loaded
            .files
            .into_iter()
            .find(|file| file.path == path)
            .map(|file| file.content.into_owned())
    }
}

/// The filename without its extension is the session ID.
fn stem(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_owned())
}

/// The subagent's task description.
fn description(transcript: &Path) -> Option<String> {
    /// Extracts the subagent's task description from the metadata file next to the transcript.
    #[derive(Deserialize)]
    struct Meta {
        description: Option<String>,
    }
    let meta = text::read_start(&transcript.with_extension("meta.json"), META_BYTES)?;
    serde_json::from_slice::<Meta>(&meta).ok()?.description
}
