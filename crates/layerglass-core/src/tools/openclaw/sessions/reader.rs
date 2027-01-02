//! Uses message origins to distinguish user input, messages forwarded across sessions, and
//! system-generated input. Usage comes from each message the assistant actually returns.
//! <https://github.com/openclaw/openclaw/blob/65b513ad40242d1357f02104f3d2a30d1681f6d6/src/sessions/input-provenance.ts>

use super::tools;
use crate::model::{Speaker, StepKind};
use crate::sessions::{
    Decoder, Index, Span,
    index::remember,
    message::{prose, string, text, tokens},
    speaker, time,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Keeps only files and line counts for edits awaiting results. Uses reply IDs to avoid counting
/// usage twice.
#[derive(Default)]
pub(super) struct Reader {
    pub child: bool,
    pub edits: HashMap<String, tools::Edit>,
    pub charged: HashSet<String>,
}

impl Decoder for Reader {
    /// Record timestamps include both ISO strings and message times in milliseconds.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            index.damaged += 1;
            return;
        };
        let msg = &row["message"];
        let time = msg["timestamp"]
            .as_i64()
            .or_else(|| time::parse(string(&row["timestamp"])));
        index.seen(time);
        match string(&row["type"]) {
            "settings" => {
                remember(&mut index.info.permissions, string(&row["permission"]));
                remember(&mut index.info.efforts, string(&row["effort"]));
            }
            "session" => {
                index.info.native_id = string(&row["id"]).to_string();
                index.folder = row["cwd"].as_str().map(String::from);
            }
            "model_change" => index.model(string(&row["modelId"]), time, at),
            "thinking_level_change" => {
                remember(&mut index.info.efforts, string(&row["thinkingLevel"]))
            }
            "compaction" | "branch_summary" => prose(
                index,
                StepKind::Compaction,
                string(&row["summary"]),
                time,
                at,
                0,
            ),
            "custom_message" => index.turn(Speaker::Automatic, &words(&row), time, at),
            "message" => match string(&msg["role"]) {
                "user" => {
                    let value = words(&row);
                    let who = match string(&msg["provenance"]["kind"]) {
                        _ if runtime_context(msg) => Speaker::Automatic,
                        "inter_session" => Speaker::Agent,
                        "internal_system" => Speaker::Automatic,
                        "" if self.child => Speaker::Agent,
                        "" | "external_user" => speaker::of(&value).unwrap_or(Speaker::User),
                        _ => Speaker::Unknown,
                    };
                    if !value.is_empty() {
                        index.turn(who, &value, time, at)
                    }
                }
                "assistant" => {
                    if let Some(origin) = forwarded(msg) {
                        index.turn(origin, &words(&row), time, at);
                    } else {
                        self.reply(index, msg, time, at);
                    }
                }
                "toolResult" => tools::result(self, index, msg, time, at),
                "system" | "custom" => index.turn(Speaker::Automatic, &words(&row), time, at),
                other => index.unknown(other),
            },
            "session_info" => index.title = row["name"].as_str().map(String::from),
            // Labels and extension state don't indicate an action. Visible custom messages use
            // `custom_message` separately.
            "label" | "custom" => {}
            other => index.unknown(other),
        }
    }
}

/// Runtime context accepts only plain text. Inputs with attachments retain their original
/// classification by source.
fn runtime_context(msg: &Value) -> bool {
    let body = &msg["content"];
    (msg.get("runtimeContext").is_some() || msg["runtimeContextCarrier"] == true)
        && (body.is_string()
            || body.as_array().is_some_and(|blocks| {
                blocks
                    .iter()
                    .all(|part| part["type"] == "text" && part["text"].is_string())
            }))
}

/// Subagent results forwarded by the Gateway still belong to the originating agent. They don't
/// indicate a model switch in the main session.
fn forwarded(msg: &Value) -> Option<Speaker> {
    if msg["provider"] != "openclaw" {
        return None;
    }
    match string(&msg["model"]) {
        "delivery-mirror"
            if msg["openclawDeliveryMirror"]["kind"] == "subagent-completion-direct" =>
        {
            Some(Speaker::Agent)
        }
        "automation-result" if msg["openclawAutomation"]["kind"] == "subagent-completion" => {
            Some(Speaker::Agent)
        }
        "delivery-mirror" | "gateway-injected" => Some(Speaker::Automatic),
        _ => None,
    }
}

impl Reader {
    /// A reply can interleave thinking, text, and multiple tool calls in sequence.
    fn reply(&mut self, index: &mut Index, msg: &Value, time: Option<i64>, at: Span) {
        index.model(string(&msg["model"]), time, at);
        if let Some(provider) = msg["provider"].as_str() {
            index.info.provider = Some(crate::redact::mask(provider));
        }
        if msg["usage"].is_object()
            && msg["responseId"]
                .as_str()
                .is_none_or(|id| self.charged.insert(id.to_string()))
        {
            usage(index, &msg["usage"])
        }
        for (n, block) in msg["content"].as_array().into_iter().flatten().enumerate() {
            match string(&block["type"]) {
                "thinking" => prose(
                    index,
                    StepKind::Thinking,
                    string(&block["thinking"]),
                    time,
                    at,
                    n,
                ),
                "text" => prose(index, StepKind::Reply, string(&block["text"]), time, at, n),
                "toolCall" => tools::start(self, index, block, n, time, at),
                other => index.unknown(other),
            }
        }
        let error = string(&msg["errorMessage"]);
        match string(&msg["stopReason"]) {
            "aborted" => prose(index, StepKind::Interruption, error, time, at, 0),
            "error" => prose(index, StepKind::ServiceError, error, time, at, 0),
            _ => {}
        }
    }
}

/// OpenClaw reports regular input, cache hits, and cache writes separately. Missing usage or cost
/// doesn't count as zero.
fn usage(index: &mut Index, usage: &Value) {
    if usage["usageReport"]["state"] != "unavailable"
        && let Some(input) = usage["input"].as_u64()
    {
        let n = |key: &str| usage[key].as_u64().unwrap_or_default();
        tokens(
            index,
            input.saturating_add(n("cacheWrite")),
            n("cacheRead"),
            n("output"),
            None,
        );
    }
    let cost = &usage["cost"];
    if cost["status"] != "unavailable"
        && let Some(value) = cost["total"].as_f64()
    {
        index.info.cost = Some(
            index
                .info
                .cost
                .unwrap_or_default()
                .saturating_add((value * 1_000_000.).round() as u64),
        );
    }
}

/// Shows cross-session messages only in the timeline and excludes them from user input.
pub(super) fn words(row: &Value) -> String {
    if row["type"] == "custom_message" {
        return text(&row["content"]);
    }
    let msg = &row["message"];
    if msg["role"] == "toolResult" {
        return tools::answer(msg).unwrap_or_default();
    }
    text(&msg["content"])
}
