//! Reads Codex session records. Each session lives in
//! `sessions/<year>/<month>/<day>/rollout-*.jsonl` and moves to `archived_sessions/` when archived.
//! The official documentation doesn't describe the format. The fields below were checked against
//! records from versions 0.177.4 through 0.180.0.
//!
//! Paginated history uses processed completion items. Older history stores separate messages and
//! tool events. Subagent files start with history inherited from the parent. Records before
//! `subagent_history_start_ordinal` don't belong to the subagent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::reader::Reader;
use super::records::{Meta, Row, World, item};
use super::{body, shell};
use crate::sessions::{Candidate, Decoder, Part, Resume, SessionFormat, Step};
use crate::sources::text;

/// Maximum bytes to read from the first line. It contains the full system instructions and usually
/// spans tens of KB.
const HEAD_BYTES: usize = 2 * 1024 * 1024;

/// Maximum bytes to read from the session name index.
const NAMES_BYTES: usize = 16 * 1024 * 1024;

/// The Codex session format.
pub(crate) struct Rollouts;

impl SessionFormat for Rollouts {
    /// Lists sessions in the active and archive directories.
    fn find(&self, home: &Path, _: &crate::Roots) -> crate::sessions::Locations {
        let mut names = names(home);
        let files = super::files(home)
            .into_iter()
            .filter_map(|path| candidate(path, &mut names))
            .collect();
        crate::sessions::Locations {
            files,
            ..Default::default()
        }
    }

    /// Builds the Codex resume command from the session ID.
    /// <https://learn.chatgpt.com/docs/developer-commands>
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "codex resume",
            id: &found.id,
            home: Some(super::super::HOME_VARIABLE),
        }
    }

    /// Reads Codex events line by line, distinguishing main sessions from subagent sessions.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(Reader::new(child))
    }

    /// Reads additional fields from both old and new completion events and from legacy shell calls.
    fn details(
        &self,
        step: &Step,
        call: &str,
        _: Option<&str>,
        _: &[String],
    ) -> crate::model::StepDetails {
        use crate::model::{StepDetails, StepFact::*, StepKind};
        use crate::sessions::facts::json;
        let row = json(call);
        let payload = &row["payload"];
        let value = payload.get("item").unwrap_or(payload);
        let mut d = StepDetails::default();
        match step.kind {
            StepKind::Command | StepKind::Read | StepKind::Search => {
                let parsed = value["arguments"].as_str().map(json);
                let args = parsed
                    .as_ref()
                    .or(value.get("action"))
                    .unwrap_or(&value["arguments"]);
                let cwd = value
                    .get("cwd")
                    .or(args.get("workdir"))
                    .unwrap_or(&args["cwd"]);
                d.command(
                    &args["justification"],
                    cwd,
                    args["timeout_ms"].as_u64(),
                    false,
                );
            }
            StepKind::Mcp => d.field(
                value["server"]
                    .as_str()
                    .or(value["invocation"]["server"].as_str()),
                |name| Server { name },
            ),
            StepKind::Web => d.found(
                value["results"]
                    .as_array()
                    .and_then(|r| r.len().try_into().ok()),
                None,
            ),
            StepKind::Subagent => d.field(Some(&step.title), |name| Agent { name }),
            _ => {}
        }
        d
    }

    /// Extracts text separately for notices and service errors because they contain no model reply.
    fn parts(&self, step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
        if matches!(
            step.kind,
            crate::model::StepKind::Notice | crate::model::StepKind::ServiceError
        ) {
            let row = crate::sessions::facts::json(call);
            let value = &row["payload"];
            let body = value["message"]
                .as_str()
                .or(value["error"]["message"].as_str())
                .or(value["summary"].as_str())
                .or(value["goal"]["objective"].as_str())
                .unwrap_or(&step.title);
            return Part::text(crate::model::PartKind::Prose, body)
                .into_iter()
                .collect();
        }
        if step.kind == crate::model::StepKind::Command && !step.call_id.is_empty() {
            return shell::parts(call, result);
        }
        item(call).map_or_else(Vec::new, |item| body::parts(step, &item))
    }

    /// Extracts the message body from this session record.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        Some(item(line)?.words())
    }

    /// Reconstructs AGENTS.md from the environment information saved in the session.
    fn rule(&self, line: &str, _path: &str) -> Option<String> {
        let row: Row = serde_json::from_str(line).ok()?;
        let world: World = serde_json::from_str(row.payload?.get()).ok()?;
        Some(world.state.agents_md?.text)
    }
}

/// Extracts the ID, directory and parent session from the first line. Omits automatic approval
/// sessions because they belong to neither the user nor a subagent the user would recognize.
fn candidate(path: PathBuf, names: &mut HashMap<String, String>) -> Option<Candidate> {
    let line = text::first_line(&path, HEAD_BYTES)?;
    let row: Row = serde_json::from_slice(&line).ok()?;
    if row.kind.as_ref() != "session_meta" {
        return None;
    }
    let meta: Meta = serde_json::from_str(row.payload?.get()).ok()?;
    if meta.thread_source.as_deref() == Some("guardian_review") {
        return None;
    }
    let title = names.remove(&meta.id).or(meta.agent_nickname);
    Some(Candidate {
        title,
        folder: Some(meta.cwd),
        parent: meta.parent_thread_id,
        id: meta.id,
        path,
        ..Default::default()
    })
}

/// Reads user-visible names from `session_index.jsonl`. The last nonblank title read for each
/// session wins.
fn names(home: &Path) -> HashMap<String, String> {
    /// Extracts the session ID and title from one index line.
    #[derive(Deserialize)]
    struct Named {
        id: String,
        thread_name: String,
    }
    let bytes = text::read_start(&home.join("session_index.jsonl"), NAMES_BYTES);
    bytes
        .unwrap_or_default()
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Named>(line).ok())
        .filter(|named| !named.thread_name.trim().is_empty())
        .map(|named| (named.id, named.thread_name))
        .collect()
}
