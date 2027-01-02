//! OpenCode 2.x message bodies and content blocks stored in a separate table.
//! <https://github.com/anomalyco/opencode/blob/e78283a2217c8c7501c5b45a4687ab1781f8e8c2/packages/schema/src/session-message.ts>

/// Reads the read-only copy.
mod database;
/// Tools the model calls and their output.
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

/// The default configuration directory corresponds to the database in the user's data directory.
pub(super) struct Transcripts;

impl SessionFormat for Transcripts {
    /// Other configuration directories added manually have no confirmed database association.
    fn find(&self, home: &Path, roots: &crate::Roots) -> Locations {
        let mut found = Locations::default();
        let db = roots.home.join(super::projects::DATABASE);
        if home == roots.home.join(super::INFO.root) && !paths::missing(&db) {
            found.databases.push((db, &database::Store));
        }
        found
    }

    /// Uses arguments from `opencode --help`. All sessions here are in the default location.
    fn resume<'a>(&self, found: &'a Candidate) -> Resume<'a> {
        Resume {
            command: "opencode --session",
            id: &found.id,
            home: None,
        }
    }

    /// Messages with the user role in a child session come from the parent agent.
    fn decoder(&self, child: bool) -> Box<dyn Decoder> {
        Box::new(Reader {
            child,
            busy: false,
            reported: false,
        })
    }

    /// Decodes standalone and embedded blocks the same way. Messages may contain commands and tool
    /// results directly.
    fn details(
        &self,
        step: &Step,
        call: &str,
        result: Option<&str>,
        related: &[String],
    ) -> crate::model::StepDetails {
        tools::details(step, call, result, related)
    }

    /// Reads content at the indexed location.
    fn parts(&self, step: &Step, call: &str, _: Option<&str>) -> Vec<Part> {
        let Ok(row) = serde_json::from_str::<Value>(call) else {
            return vec![];
        };
        let value = if row["type"] == "assistant" && step.kind != StepKind::ServiceError {
            &row["content"][step.block]
        } else {
            &row
        };
        if step.kind.is_operation() {
            return tools::parts(value, step);
        }
        let body = match step.kind {
            StepKind::Compaction => summary(value),
            StepKind::ServiceError => error(value),
            StepKind::Notice => notice(value),
            _ => string(&value["text"]),
        };
        Part::text(PartKind::Prose, body).into_iter().collect()
    }

    /// The question tool stores the user's own words in structured answers.
    fn words(&self, line: &str, block: usize) -> Option<String> {
        let row: Value = serde_json::from_str(line).ok()?;
        if row["type"] == "assistant" {
            return tools::answer(&row["content"][block]);
        }
        tools::answer(&row).or_else(|| row["text"].as_str().map(String::from))
    }

    /// Looks for the recorded file only in this session's instruction snapshot.
    fn rule(&self, line: &str, path: &str) -> Option<String> {
        let row: Value = serde_json::from_str(line).ok()?;
        files(&row).iter().find(|item| item["path"] == path)?["content"]
            .as_str()
            .map(String::from)
    }
}

/// Shows the new name from the record when the agent or workspace changes.
fn notice(row: &Value) -> &str {
    row["agent"]
        .as_str()
        .or(row["location"]["directory"].as_str())
        .or(row["subpath"].as_str())
        .unwrap_or_else(|| string(&row["type"]))
}

/// Working directory instructions can be stored as one file or a list of files.
fn files(row: &Value) -> &[Value] {
    let value = &row["files"];
    value
        .as_array()
        .map_or_else(|| std::slice::from_ref(value), Vec::as_slice)
}

/// The final failure replaces earlier retry errors for the same reply.
fn error(row: &Value) -> &str {
    row["error"]["message"]
        .as_str()
        .or(row["retry"]["error"]["message"].as_str())
        .unwrap_or_default()
}

/// Failed compaction has only an error description. The `reason` field records what triggered
/// compaction.
fn summary(row: &Value) -> &str {
    if row["status"] == "failed" {
        error(row)
    } else {
        string(&row["summary"])
    }
}

/// An idle marker ends a turn. Additional requests before that marker count as interjections.
struct Reader {
    child: bool,
    busy: bool,
    reported: bool,
}

impl Decoder for Reader {
    /// Uses per-message usage to group token counts when available. For older records, uses only
    /// the totals from `session_v2`.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            index.damaged += 1;
            return;
        };
        let time = row["time"]["created"].as_i64().or(row["time"].as_i64());
        index.seen(time);
        index.seen(row["time"]["completed"].as_i64());
        let model = if row["model"].is_object() {
            &row["model"]
        } else {
            &row["metadata"]["model"]
        };
        index.model(string(&model["id"]), time, at);
        remember(&mut index.info.efforts, string(&model["variant"]));
        if let Some(input) = row["tokens"]["input"].as_u64() {
            if !self.reported {
                index.info.tokens = None;
                self.reported = true;
            }
            let t = &row["tokens"];
            let reasoning = t["reasoning"].as_u64();
            tokens(
                index,
                input.saturating_add(t["cache"]["write"].as_u64().unwrap_or_default()),
                t["cache"]["read"].as_u64().unwrap_or_default(),
                t["output"]
                    .as_u64()
                    .unwrap_or_default()
                    .saturating_add(reasoning.unwrap_or_default()),
                reasoning,
            );
        }
        match string(&row["type"]) {
            "session" => {
                index.version = row["version"].as_str().map(String::from);
                let n = |k: &str| row[k].as_u64().unwrap_or_default();
                if row["input"].is_number() {
                    index.info.tokens = Some(crate::model::TokenUse {
                        input: n("input").saturating_add(n("write")),
                        cached: n("read"),
                        output: n("output").saturating_add(n("reasoning")),
                        thinking: row["reasoning"].as_u64(),
                    });
                }
                index.info.cost = row["cost"]
                    .as_f64()
                    .map(|v| (v * 1_000_000.).round() as u64);
            }
            "instructions" => {
                for file in files(&row) {
                    if let Some(path) = file["path"].as_str()
                        && file["content"].is_string()
                    {
                        index.rule(path, false, index.started, at);
                    }
                }
            }
            "user" | "system" | "synthetic" | "skill" => {
                if row["type"] == "skill"
                    && let Some(name) = row["skill"].as_str()
                {
                    index.used(crate::model::UsedKind::Skill, name, false);
                }
                let body = string(&row["text"]);
                let who = if row["type"] == "user" {
                    if self.child {
                        Speaker::Agent
                    } else {
                        let input = if self.busy {
                            Speaker::Interjection
                        } else {
                            Speaker::User
                        };
                        self.busy = true;
                        speaker::of(body).unwrap_or(input)
                    }
                } else if body.starts_with("<background-result kind=\"subagent\">") {
                    Speaker::Agent
                } else {
                    Speaker::Automatic
                };
                index.turn(who, body, time, at);
            }
            "assistant" => {
                self.busy = true;
                if let Some(blocks) = row["content"].as_array() {
                    for (n, part) in blocks.iter().enumerate() {
                        block(part, n, time, at, index)
                    }
                }
                if row["error"].is_object() || row["retry"]["error"].is_object() {
                    let when = if row["error"].is_object() {
                        time
                    } else {
                        row["retry"]["at"].as_i64().or(time)
                    };
                    index.seen(when);
                    prose(index, StepKind::ServiceError, error(&row), when, at, 0);
                }
            }
            "reasoning" | "text" | "tool" | "shell" => block(&row, 0, time, at, index),
            "compaction" => {
                let mut step = text_step(StepKind::Compaction, summary(&row), time, at, 0);
                step.has_content |= row["reason"].is_string();
                step.status = match string(&row["status"]) {
                    "running" => StepStatus::Unfinished,
                    "failed" => StepStatus::Failed,
                    _ => StepStatus::Done,
                };
                index.step(step);
            }
            "idle" => {
                if row["outcome"] == "interrupted" {
                    prose(index, StepKind::Interruption, "", time, at, 0)
                } else if row["outcome"] == "failed" {
                    let reason = error(&row);
                    let repeated = self.busy
                        && index.steps.last().is_some_and(|step| {
                            step.kind == StepKind::ServiceError
                                && step.title == crate::sessions::excerpt::keep(reason)
                        });
                    if !repeated {
                        prose(index, StepKind::ServiceError, reason, time, at, 0);
                    }
                }
                self.busy = false;
            }
            // The model reference was already handled when reading the message header.
            "model-switched" => {}
            "location-switched" | "agent-switched" => {
                prose(index, StepKind::Notice, notice(&row), time, at, 0)
            }
            other => index.unknown(other),
        }
    }
}

/// Uses the block's creation time, then the message time, then the last indexed time. Reasoning and
/// tool blocks can also record completion times.
fn block(row: &Value, n: usize, time: Option<i64>, at: Span, index: &mut Index) {
    let time = row["time"]["created"].as_i64().or(time).or(index.last);
    match string(&row["type"]) {
        "reasoning" => {
            let mut step = text_step(StepKind::Thinking, string(&row["text"]), time, at, n);
            step.duration = elapsed(
                row["time"]["created"].as_i64(),
                row["time"]["completed"].as_i64(),
            );
            index.step(step);
        }
        "text" => prose(index, StepKind::Reply, string(&row["text"]), time, at, n),
        "tool" | "shell" => tools::record(row, n, time, at, index),
        other => index.unknown(other),
    }
}
