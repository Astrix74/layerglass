//! Each Kimi Code session directory contains one state file and a separate wire.jsonl for each
//! agent.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/wire/wireService.ts>

/// Additional events, tasks and hooks.
mod events;
/// Events and messages in a session.
mod reader;
/// Tool calls, approvals and results.
mod tools;

use crate::fs::{paths, walk};
use crate::sessions::{
    Candidate, Confirmation, Decoder, Locations, Part, Resume, SessionError, SessionFormat, Step,
};
use crate::sources::text;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

/// The main agent in each session is `main`. Other agent IDs are unique only within that session.
pub(super) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Reads the client and working directory from the state and uses only existing subdirectories
    /// for agent paths.
    fn find(&self, home: &Path, _: &crate::Roots) -> Locations {
        let mut found = Locations::default();
        for project in walk::folders_in(&home.join("sessions")) {
            for dir in walk::folders_in(&project) {
                let Some(state) = text::read_start(&dir.join("state.json"), 1024 * 1024)
                    .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
                else {
                    continue;
                };
                let Some(id) = state["id"].as_str().or_else(|| dir.file_name()?.to_str()) else {
                    continue;
                };
                let confirm = confirm_state(&dir, id);
                let scoped = |name: &str| {
                    if name == "main" {
                        id.to_string()
                    } else {
                        format!("{id}/{name}")
                    }
                };
                for agent in walk::folders_in(&dir.join("agents")) {
                    let Some(name) = agent.file_name().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    let meta = &state["agents"][name];
                    let parent = meta["labels"]["parentAgentId"]
                        .as_str()
                        .or(meta["parentAgentId"].as_str())
                        .unwrap_or("main");
                    let child = name != "main";
                    found.files.push(Candidate {
                        id: scoped(name),
                        reference: child.then(|| name.to_owned()),
                        path: agent.join("wire.jsonl"),
                        folder: state["cwd"].as_str().map(String::from),
                        parent: child.then(|| scoped(parent)),
                        title: if child {
                            meta["description"].as_str()
                        } else {
                            state["title"].as_str()
                        }
                        .map(String::from),
                        client: state["clientKind"].as_str().map(String::from),
                        updated: state["updatedAt"].as_i64(),
                        confirm: Some(Arc::clone(&confirm)),
                        ..Default::default()
                    });
                }
            }
        }
        found
    }

    /// Builds the Kimi Code resume command from the session ID.
    /// <https://moonshotai.github.io/kimi-code/en/reference/kimi-command.html>
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "kimi --session",
            id: &found.id,
            home: Some("KIMI_CODE_HOME"),
        }
    }

    /// Subagents receive tasks from the main agent.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(reader::Reader {
            child,
            ..Default::default()
        })
    }

    /// Reads additional facts from call display data and separate task events.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        events::details(step, call, result, related)
    }

    /// Reads the indexed reply and extracts the requested reasoning, text or tool call.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
        let Ok(row) = events::decode(call) else {
            return vec![];
        };
        let message = reader::message(&row);
        if step.kind.is_operation() {
            let result = result.and_then(|r| events::decode(r).ok());
            return tools::parts(step, message, result.as_ref());
        }
        let body = reader::body(&row, step.block);
        Part::text(crate::model::PartKind::Prose, body)
            .into_iter()
            .collect()
    }

    /// Interaction events store answers to questions and feedback on rejections.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        let row = events::decode(line).ok()?;
        Some(reader::words(&row))
    }

    /// The recorded system prompt doesn't preserve enough information to reconstruct individual
    /// files.
    fn rule(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// The main session and its subagents share a state file. The working directory can change there
/// without any new lines in the agent log.
fn confirm_state(dir: &Path, id: &str) -> Confirmation {
    let path = dir.join("state.json");
    let id = id.to_owned();
    Arc::new(move |found| {
        let bytes = text::read_start(&path, 1024 * 1024).ok_or_else(|| {
            if paths::missing(&path) {
                SessionError::SessionGone
            } else {
                SessionError::Records
            }
        })?;
        let state: Value = serde_json::from_slice(&bytes).map_err(|_| SessionError::Records)?;
        let current = state["id"]
            .as_str()
            .or_else(|| path.parent()?.file_name()?.to_str());
        if current != Some(id.as_str()) || state["cwd"].as_str() != found.folder.as_deref() {
            return Err(SessionError::SessionGone);
        }
        Ok(())
    })
}
