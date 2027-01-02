//! ZCode stores messages and content blocks in separate tables. Each message identifies its actual
//! source. Tool results and body text expand separately by block.
//! <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/contracts/src/interfaces/session-store.port.ts>

/// Sessions, messages, and content blocks.
mod database;
/// Tool status and diffs.
mod tools;

use crate::fs::paths;
use crate::model::{PartKind, Speaker, StepKind, StepStatus};
use crate::sessions::{
    Candidate, Decoder, Index, Locations, Part, Resume, SessionFormat, Span, Step,
    index::remember,
    message::{elapsed, prose, string, text_step, tokens},
    speaker,
};
use serde_json::Value;
use std::path::Path;

/// Distinguishes subagents, workflow subtasks, and side questions by child task type. Branches can
/// open independently.
/// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/adapters/src/storage/session-store/repositories/sessions.ts#L143-L152>
pub(super) const CHILD_TYPES: &str =
    "('subagent_child','workflow_child','nested_workflow_child','selection_side_chat')";

/// CLI sessions under the current setup's personal directory.
pub(super) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Reads only the database for this setup.
    fn find(&self, home: &Path, _: &crate::Roots) -> Locations {
        let mut found = Locations::default();
        let db = home.join(super::projects::SESSIONS);
        if !paths::missing(&db) {
            found.databases.push((db, &database::Store))
        }
        found
    }

    /// Builds ZCode's resume command from the session ID.
    /// <https://github.com/zai-org/ZCode/blob/82a618d43999f50b22115cfba5d602ec2c6b9e8b/apps/zcode-cli/packages/cli/src/arguments.ts>
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "zcode --resume",
            id: &found.id,
            home: None,
        }
    }

    /// Excludes tasks the parent session assigns to a subagent from user input.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(Reader {
            child,
            speaker: Some(Speaker::Unknown),
            summary: false,
            counted: false,
            measured: false,
            priced: false,
            time: None,
        })
    }

    /// Thinking, replies, summaries, and tool actions have separate block row IDs. Recovers
    /// additional details from tool results and compaction boundaries.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        tools::details(step, call, result, related)
    }

    /// Reads the body at the location stored in the index.
    fn parts(&self, step: &Step, call: &str, _: Option<&str>) -> Vec<Part> {
        let Ok(row) = serde_json::from_str::<Value>(call) else {
            return vec![];
        };
        if step.kind.is_operation() {
            return tools::parts(&row, step);
        }
        Part::text(PartKind::Prose, body(&row))
            .into_iter()
            .collect()
    }

    /// Answers to questions are stored separately from regular input.
    fn words(&self, line: &str, _: usize) -> Option<String> {
        let row: Value = serde_json::from_str(line).ok()?;
        tools::answer(&row).or_else(|| row["text"].as_str().map(String::from))
    }

    /// Sessions save an environment snapshot but omit the text of individual rules loaded.
    fn rule(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// The current message's source. An absent speaker indicates a model reply. Summaries have a
/// separate marker.
struct Reader {
    child: bool,
    speaker: Option<Speaker>,
    summary: bool,
    counted: bool,
    measured: bool,
    priced: bool,
    time: Option<i64>,
}

impl Decoder for Reader {
    /// Each message is immediately followed by all its blocks. Reply tokens are counted only once
    /// even when `step-finish` also reports them.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            index.damaged += 1;
            return;
        };
        let clock = if row["state"]["time"].is_object() {
            &row["state"]["time"]
        } else {
            &row["time"]
        };
        let start = clock["start"]
            .as_i64()
            .or(clock["created"].as_i64())
            .or(row["created"].as_i64());
        index.seen(start);
        index.seen(clock["end"].as_i64().or(clock["completed"].as_i64()));
        if let Some(role) = row["role"].as_str() {
            self.time = start;
            self.summary = row["summary"] == true || row["semantics"]["kind"] == "compact_summary";
            self.speaker = match role {
                "user" => Some(origin(&row, self.child)),
                "assistant" => None,
                other => {
                    index.unknown(other);
                    Some(Speaker::Unknown)
                }
            };
            if role == "assistant" {
                self.measured = false;
                self.counted = row["tokens"]["input"].is_number();
                self.priced = row["cost"].is_number();
                reply(&row, start, at, index);
            } else if role == "user" {
                index.model(string(&row["modelSelection"]["modelId"]), start, at);
                if let Some(branch) = row["contextSnapshot"]["envInfo"]["gitBranch"].as_str() {
                    index.branch = Some(branch.to_owned());
                }
            }
            return;
        }
        let time = start.or(self.time);
        match string(&row["type"]) {
            "duration" => index.worked(row["durationMs"].as_u64()),
            "request" if self.speaker.is_none() => {
                if let Some(provider) = row["provider"].as_str() {
                    index.info.provider = Some(crate::redact::mask(provider));
                }
                if !self.counted {
                    reply(&row, time, at, index);
                    self.measured = true;
                }
            }
            "session" => index.version = row["version"].as_str().map(String::from),
            "text" if self.summary => prose(index, StepKind::Compaction, body(&row), time, at, 0),
            "text" => {
                let value = body(&row);
                if let Some(who) = self.speaker {
                    let who = if who == Speaker::User
                        && (row["synthetic"] == true || row["ignored"] == true)
                    {
                        Speaker::Automatic
                    } else {
                        speaker::of(value).unwrap_or(who)
                    };
                    if !value.is_empty() {
                        index.turn(who, value, time, at)
                    }
                } else {
                    prose(index, StepKind::Reply, value, time, at, 0)
                }
            }
            "reasoning" => {
                let mut step = text_step(StepKind::Thinking, body(&row), time, at, 0);
                step.duration = elapsed(clock["start"].as_i64(), clock["end"].as_i64());
                index.step(step);
            }
            "tool" => tools::record(&row, time, at, index),
            "timeline" if row["timelineType"] == "model_change" => index.model(
                row["toModelSelection"]["modelId"]
                    .as_str()
                    .unwrap_or_else(|| string(&row["toModel"]["modelId"])),
                time,
                at,
            ),
            "timeline" if row["timelineType"] == "context_compaction" => {
                compaction(index, &row, time, at)
            }
            "compaction" => compaction(index, &row, time, at),
            "retry" => prose(index, StepKind::ServiceError, body(&row), time, at, 0),
            "timeline" => prose(index, StepKind::Notice, body(&row), time, at, 0),
            "step-finish" if self.speaker.is_none() => {
                let mut step = row;
                if self.counted || self.measured {
                    step["tokens"] = Value::Null;
                }
                if self.priced {
                    step["cost"] = Value::Null;
                }
                reply(&step, time, at, index);
            }
            // Workspace snapshots, internal step markers, and references to files or agents in
            // prompts don't represent actions taken.
            "snapshot" | "patch" | "step-start" | "step-finish" | "file" | "agent" | "subtask" => {}
            other => index.unknown(other),
        }
    }
}

/// Falls back to the source and synthetic flag for older messages without semantic fields.
fn origin(row: &Value, child: bool) -> Speaker {
    let semantics = &row["semantics"];
    if child
        || semantics["kind"] == "subagent_notification"
        || matches!(string(&row["source"]), "subagent_message" | "subagent")
    {
        return Speaker::Agent;
    }
    match string(&semantics["origin"]) {
        "real_user" => Speaker::User,
        "agent_runtime" | "system" => Speaker::Automatic,
        "" if row["synthetic"] == true || row["source"].is_string() => Speaker::Automatic,
        "" => Speaker::User,
        _ => Speaker::Unknown,
    }
}

/// The model, usage, and error come from the same reply. Input usage already includes cache reads
/// and writes.
fn reply(row: &Value, time: Option<i64>, at: Span, index: &mut Index) {
    if let Some(model) = row["modelId"].as_str().or(row["modelID"].as_str()) {
        index.model(model, time, at)
    }
    remember(&mut index.info.efforts, string(&row["reasoningLevel"]));
    let usage = &row["tokens"];
    if let Some(input) = usage["input"].as_u64() {
        let cached = usage["cache"]["read"].as_u64().unwrap_or_default();
        let input = if input == 0 {
            cached.saturating_add(usage["cache"]["write"].as_u64().unwrap_or_default())
        } else {
            input
        };
        tokens(
            index,
            input.saturating_sub(cached),
            cached,
            usage["output"].as_u64().unwrap_or_default(),
            usage["reasoning"].as_u64(),
        );
    }
    if let Some(cost) = row["cost"].as_f64() {
        index.info.cost = Some(
            index
                .info
                .cost
                .unwrap_or_default()
                .saturating_add((cost * 1_000_000.).round() as u64),
        );
    }
    if row["error"].is_object() {
        let kind = if matches!(
            string(&row["error"]["name"]),
            "MessageAbortedError" | "turn_cancelled"
        ) || body(row) == "Turn was cancelled."
        {
            StepKind::Interruption
        } else {
            StepKind::ServiceError
        };
        prose(index, kind, body(row), time, at, 0);
    }
}

/// No summary exists when compaction starts. Canceling compaction doesn't produce a completed
/// summary either.
fn compaction(index: &mut Index, row: &Value, time: Option<i64>, at: Span) {
    let mut step = text_step(StepKind::Compaction, body(row), time, at, 0);
    step.has_content |= row["compactBoundary"].is_object() || row["trigger"].is_string();
    step.status = match string(&row["status"]) {
        "started" => StepStatus::Unfinished,
        "interrupted" | "cancelled" => StepStatus::Interrupted,
        "failed" => StepStatus::Failed,
        _ => StepStatus::Done,
    };
    step.duration = elapsed(row["time"]["start"].as_i64(), row["time"]["end"].as_i64());
    index.step(step);
}

/// The recorded text block, timeline description, or model service error.
fn body(row: &Value) -> &str {
    if (row["timelineType"] == "context_compaction" || row["type"] == "compaction")
        && let Some(reason) = row["reason"].as_str().filter(|s| !s.is_empty())
        && matches!(
            string(&row["status"]),
            "failed" | "interrupted" | "cancelled"
        )
    {
        return reason;
    }
    row["text"]
        .as_str()
        .or(row["timelineText"].as_str())
        .or(row["error"]["data"]["message"].as_str())
        .or(row["error"]["name"].as_str())
        .or(row["verification"]["reason"].as_str())
        .or(row["timelineType"].as_str())
        .unwrap_or_default()
}
