//! Kimi writes user input into the context a second time. The reader uses input events to identify
//! interruptions and skips matching copies when appending messages.

use super::tools;
use crate::model::{Speaker, StepKind};
use crate::sessions::{
    Decoder, Index, Span,
    index::remember,
    message::{prose, string, text},
    speaker,
};
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// An input that hasn't reached the context yet. Older records lack message IDs, so the reader
/// matches them by a digest of the full text.
pub(super) struct Pending {
    id: Option<Box<str>>,
    digest: u64,
}

/// Retains only a digest for matching to avoid storing another copy of the input.
fn digest(value: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// Tracks pending input, interactions, calls, edits, tasks, cancellation and usage across entries.
#[derive(Default)]
pub(super) struct Reader {
    pub child: bool,
    pub pending: Vec<Pending>,
    pub interactions: HashMap<String, String>,
    pub edits: HashMap<String, crate::sessions::index::Change>,
    pub cancelled: bool,
    pub calls: HashMap<String, usize>,
    pub tasks: HashMap<String, usize>,
    pub steps: Vec<(bool, crate::model::TokenUse)>,
}

impl Decoder for Reader {
    /// Matches display events to messages by ID to avoid counting the same action twice.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = super::events::decode(line) else {
            index.damaged += 1;
            return;
        };
        let time = row["time"].as_i64().or(row["created_at"].as_i64());
        index.seen(time);
        let kind = string(&row["type"])
            .strip_prefix("human.")
            .unwrap_or(string(&row["type"]));
        match kind {
            "config.update" | "profile.bind" | "llm.request" => {
                index.model(string(&row["modelAlias"]), time, at);
                if let Some(effort) = row["thinkingEffort"]
                    .as_str()
                    .or(row["thinkingLevel"].as_str())
                {
                    remember(&mut index.info.efforts, effort);
                }
            }
            "environment.set_binding" => index.folder = row["cwd"].as_str().map(String::from),
            "permission.set_mode" => remember(&mut index.info.permissions, string(&row["mode"])),
            "usage.record" | "turn.step.completed" => {
                if index.model.is_none() {
                    index.model(string(&row["model"]), time, at);
                }
                if row["usage"].is_object() {
                    super::events::usage(self, index, &row["usage"], kind == "usage.record");
                }
            }
            "tool.call.started" => {
                tools::calls(self, message(&row), time, at, index, true);
            }
            "tool.result" => tools::result(self, &row, time, at, index),
            "task.started" | "task.terminated" => super::events::task(self, &row, time, at, index),
            "subagent.completed" | "subagent.failed" | "subagent.cancelled" => {
                super::events::child(&row, time, at, index)
            }
            "mcp.server_failed" | "mcp.tools_discovered" => {
                index.server(
                    string(&row["serverName"]),
                    (kind == "mcp.server_failed").then_some(false),
                    row["error"]
                        .as_str()
                        .unwrap_or_else(|| string(&row["error"]["message"])),
                );
            }
            "context.update_token_count" => {
                if let Some(used) = row["tokenCount"].as_u64() {
                    index.context(used, None);
                }
            }
            "turn.prompt"
            | "turn.steer"
            | "agent.input.submitted"
            | "agent.input.steered"
            | "agent.input.notified"
            | "agent.input.reminded" => {
                let value = words(&row);
                if !value.is_empty() {
                    self.cancelled = false;
                    let who = match kind {
                        "agent.input.reminded" | "agent.input.notified" => Speaker::Automatic,
                        _ => self.speaker(
                            &row,
                            &value,
                            kind.starts_with("turn.steer") || kind.ends_with(".steered"),
                        ),
                    };
                    index.turn(who, &value, time, at);
                    let id = row["messageId"].as_str().or(row["promptId"].as_str());
                    self.pending.push(Pending {
                        id: id.map(Into::into),
                        digest: digest(&value),
                    });
                }
            }
            "context.append_message" | "agent.message.appended" => {
                let msg = message(&row);
                if super::events::origin(&row, index, time, at) {
                    return;
                }
                match string(&msg["role"]) {
                    "user" => {
                        let value = words(&row);
                        if !self.paired(msg["id"].as_str(), &value) {
                            index.turn(self.speaker(&row, &value, false), &value, time, at);
                        }
                    }
                    "system" => index.turn(Speaker::Automatic, &words(&row), time, at),
                    "assistant" => {
                        if let Some(blocks) = msg["content"].as_array() {
                            for (block, item) in blocks.iter().enumerate() {
                                let step = match string(&item["type"]) {
                                    "text" => StepKind::Reply,
                                    "think" => StepKind::Thinking,
                                    "image_url" | "audio_url" | "video_url" => continue,
                                    other => {
                                        index.unknown(other);
                                        continue;
                                    }
                                };
                                prose(index, step, &body(&row, block), time, at, block);
                            }
                        }
                        tools::calls(self, msg, time, at, index, false);
                    }
                    "tool" => tools::result(self, &row, time, at, index),
                    role => index.unknown(role),
                }
            }
            "subagent.spawned" => tools::spawn(&row, time, at, index),
            "interaction.request" | "interaction.resolved" => {
                tools::interaction(self, &row, time, at, index)
            }
            "context.apply_compaction" => {
                prose(index, StepKind::Compaction, &body(&row, 0), time, at, 0)
            }
            "turn.cancel" | "agent.turn.ended" | "turn.ended" => {
                index.worked(row["durationMs"].as_u64());
                self.steps.clear();
                let reason = row["reason"].as_str().or(row["endReason"].as_str());
                if (kind == "turn.cancel" || reason == Some("cancelled")) && !self.cancelled {
                    self.cancelled = true;
                    prose(index, StepKind::Interruption, "", time, at, 0);
                } else if reason == Some("failed") {
                    prose(index, StepKind::ServiceError, &body(&row, 0), time, at, 0);
                }
            }
            "turn.step.retrying" => {
                prose(index, StepKind::ServiceError, &body(&row, 0), time, at, 0)
            }
            // Internal checkpoints, the tool registry, message delivery and lifecycle events
            // already recorded in replies or tasks.
            "metadata"
            | "changeNotifier.snapshot"
            | "file_history.checkpoint"
            | "file_history.tracked"
            | "agent.turn.started"
            | "context.append_loop_event"
            | "context.clear"
            | "context.undo"
            | "tools.settled"
            | "tools.set_active_tools"
            | "tools.update_store"
            | "llm.tools_snapshot"
            | "permission.record_approval_result"
            | "full_compaction.begin"
            | "full_compaction.complete"
            | "full_compaction.cancel"
            | "prompt.accepted"
            | "prompt.aborted"
            | "prompt.completed"
            | "prompt.steered"
            | "subagent.started"
            | "task.waitDelivered"
            | "token_counting.measured"
            | "token_counting.turn_recorded"
            | "turn.step.interrupted" => {}
            other => index.unknown(other),
        }
    }
}

impl Reader {
    /// Matches by ID first and compares text only when either side lacks an ID. Each append
    /// consumes just one input.
    fn paired(&mut self, id: Option<&str>, value: &str) -> bool {
        let exact = id.and_then(|id| {
            self.pending
                .iter()
                .position(|p| p.id.as_deref() == Some(id))
        });
        let Some(position) = exact.or_else(|| {
            let hash = digest(value);
            self.pending
                .iter()
                .position(|p| (id.is_none() || p.id.is_none()) && p.digest == hash)
        }) else {
            return false;
        };
        self.pending.remove(position);
        true
    }

    /// Automatic reminders, forwarded tasks and unknown sources don't count as user requests.
    fn speaker(&self, row: &Value, value: &str, steer: bool) -> Speaker {
        if self.child {
            return Speaker::Agent;
        }
        if let Some(speaker) = speaker::of(value) {
            return speaker;
        }
        let origin = [
            &row["origin"],
            &row["message"]["origin"],
            &row["entry"]["origin"],
        ]
        .into_iter()
        .find(|o| o.is_object())
        .unwrap_or(&Value::Null);
        match string(&origin["kind"]) {
            "user" => {
                if steer {
                    Speaker::Interjection
                } else {
                    Speaker::User
                }
            }
            "task" => Speaker::Agent,
            "skill_activation" | "plugin_command" if origin["trigger"] == "user-slash" => {
                Speaker::User
            }
            "shell_command" if origin["phase"] == "input" => Speaker::User,
            "system_trigger" | "cron_job" | "retry" | "hook_result" | "compaction_summary"
            | "injection" | "skill_activation" | "plugin_command" | "cron_missed"
            | "shell_command" => Speaker::Automatic,
            _ => Speaker::Unknown,
        }
    }
}

/// The new format wraps the message and its source in one item. The old format stores the message
/// directly.
pub(super) fn message(row: &Value) -> &Value {
    let msg = &row["message"];
    if msg["message"].is_object() {
        &msg["message"]
    } else if msg.is_object() {
        msg
    } else {
        &row["entry"]["message"]
    }
}

/// The full text of input, answers and reasons for rejection.
pub(super) fn words(row: &Value) -> String {
    let response = &row["response"];
    if let Some(answers) = response["answers"].as_object() {
        return answers
            .iter()
            .filter_map(|(key, value)| value.as_str().or_else(|| (value == true).then_some(key)))
            .collect::<Vec<_>>()
            .join("\n");
    }
    if let Some(feedback) = response["feedback"].as_str() {
        return feedback.to_owned();
    }
    if row["input"].is_array() {
        text(&row["input"])
    } else {
        text(&message(row)["content"])
    }
}

/// Expands reasoning and body text separately. A summary doesn't count as the user's next message.
pub(super) fn body(row: &Value, block: usize) -> String {
    let item = &message(row)["content"][block];
    if let Some(s) = item["text"]
        .as_str()
        .or(item["think"].as_str())
        .or(row["error"]["message"].as_str())
        .or(row["errorMessage"].as_str())
        .or(row["summary"].as_str())
    {
        return s.to_owned();
    }
    text(&row["summary"]["content"])
}
