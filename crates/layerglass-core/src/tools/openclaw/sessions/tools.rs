//! Pairs OpenClaw `toolCall` and `toolResult` events by ID. A result may arrive after the next user
//! input.

use super::{patch, reader::Reader};
use crate::model::{PartKind, Speaker, StepKind, StepStatus};
use crate::sessions::{
    Index, Part, Span, Step,
    index::Change,
    message::{change, elapsed, replacement, string, text},
};
use serde_json::Value;

/// Extracts the user's own words from answers and comments attached to command rejections. Excludes
/// automatic approval explanations.
pub(super) fn answer(msg: &Value) -> Option<String> {
    let details = &msg["details"];
    if msg["toolName"] == "exec"
        && details["approvalNote"]["decision"] == "deny"
        && details["failureKind"] != "auto-review-denied"
    {
        return details["approvalNote"]["text"]
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .map(String::from);
    }
    if msg["toolName"] != "ask_user" || details["status"] != "answered" {
        return None;
    }
    let values = details["answers"]["answers"]
        .as_object()?
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    (!values.is_empty()).then_some(values)
}

/// Uses arguments for single-file edits. For multi-file patches, waits for the tool to confirm
/// which files it wrote to disk.
pub(super) enum Edit {
    File(Change),
    Patch(patch::Patch),
}

/// `edit` supports a list of replacements or a single pair of `oldText` and `newText` values.
fn diffs(args: &Value) -> Vec<Part> {
    let path = string(&args["path"]);
    args["edits"]
        .as_array()
        .map_or_else(|| std::slice::from_ref(args), Vec::as_slice)
        .iter()
        .filter_map(|edit| {
            Some(replacement(
                path,
                edit["oldText"].as_str()?,
                edit["newText"].as_str()?,
            ))
        })
        .collect()
}

/// Concurrent calls have distinct IDs. Records replacement line counts first and adds files to the
/// list only after a successful edit.
pub(super) fn start(
    reader: &mut Reader,
    index: &mut Index,
    block: &Value,
    n: usize,
    time: Option<i64>,
    at: Span,
) {
    let args = &block["arguments"];
    let tool = string(&block["name"]);
    let (kind, key) = match tool {
        "exec" => (StepKind::Command, "command"),
        "read" => (StepKind::Read, "path"),
        "write" | "edit" | "apply_patch" => (StepKind::Edit, "path"),
        "web_search" => (StepKind::Web, "query"),
        "web_fetch" => (StepKind::Web, "url"),
        "memory_search" => (StepKind::Search, "query"),
        "sessions_spawn" => (StepKind::Subagent, "task"),
        _ if tool.starts_with("mcp_") => (StepKind::Mcp, ""),
        _ => (StepKind::Other, ""),
    };
    let mut step = Step::new(kind, args[key].as_str().unwrap_or(tool), time, at);
    if kind == StepKind::Subagent {
        step.uses(crate::model::UsedKind::Subagent, string(&args["agentId"]));
    }
    if let Some(server) = crate::sessions::facts::mcp(tool) {
        step.uses(crate::model::UsedKind::McpServer, server);
    }
    step.has_content = true;
    step.block = n;
    step.tool = tool.into();
    step.call_id = string(&block["id"]).into();
    step.status = StepStatus::Unfinished;
    if tool == "apply_patch" {
        let patch = patch::Patch::parse(string(&args["input"]), index.folder.as_deref());
        reader
            .edits
            .insert(step.call_id.to_string(), Edit::Patch(patch));
    } else if kind == StepKind::Edit
        && let Some(path) = args["path"].as_str()
    {
        let mut edit = Change {
            path: path.to_string(),
            ..Default::default()
        };
        for hunk in diffs(args).iter().filter_map(change) {
            edit.added = edit.added.saturating_add(hunk.added);
            edit.removed = edit.removed.saturating_add(hunk.removed);
        }
        reader
            .edits
            .insert(step.call_id.to_string(), Edit::File(edit));
    }
    index.step(step);
}

/// Distinguishes rejection, pending approval, and execution failure.
fn status(msg: &Value, exit: Option<i32>) -> StepStatus {
    let details = &msg["details"];
    if msg["toolName"] == "ask_user" {
        match string(&details["status"]) {
            "delivery_failed" => return StepStatus::Failed,
            "action_unresolved" if details["reason"] == "declined" => return StepStatus::Denied,
            "action_unresolved" if details["reason"] == "cancelled" => {
                return StepStatus::Interrupted;
            }
            "action_unresolved" => return StepStatus::Failed,
            _ => {}
        }
    }
    if details["approvalReviewOutcome"] == "denied"
        || details["code"] == "SYSTEM_RUN_DENIED"
        || details["reason"] == "policy-denied"
        || matches!(
            string(&details["failureKind"]),
            "approval_required" | "auto-review-denied" | "policy-denied"
        )
    {
        return StepStatus::Denied;
    }
    match string(&details["status"]) {
        "forbidden" | "denied" | "declined" => StepStatus::Denied,
        "running" | "approval-pending" => StepStatus::Unfinished,
        "aborted" | "cancelled" => StepStatus::Interrupted,
        "failed" | "error" | "approval-unavailable" => StepStatus::Failed,
        _ if msg["isError"] == true || exit.is_some_and(|code| code != 0) => StepStatus::Failed,
        _ => StepStatus::Done,
    }
}

/// Reads the runtime's exit code and duration. Falls back to event timestamps for duration only.
/// Locates child sessions by session key.
pub(super) fn result(
    reader: &mut Reader,
    index: &mut Index,
    msg: &Value,
    time: Option<i64>,
    at: Span,
) {
    let id = string(&msg["toolCallId"]);
    let Some(number) = index.finished(id) else {
        index.unknown("unpaired toolResult");
        return;
    };
    if let Some(value) = answer(msg) {
        index.turn(Speaker::Answer, &value, time, at)
    }
    let step = &mut index.steps[number];
    let details = &msg["details"];
    step.exit_code = details["exitCode"].as_i64().and_then(|v| v.try_into().ok());
    step.duration = details["durationMs"]
        .as_u64()
        .or_else(|| elapsed(step.time, time));
    step.status = status(msg, step.exit_code);
    step.result = Some(at);
    let edit = reader.edits.remove(id);
    if step.status != StepStatus::Done {
        return;
    }
    match step.kind {
        StepKind::Subagent => step.child = details["childSessionKey"].as_str().map(Into::into),
        StepKind::Edit if details["changed"] != false => match edit {
            Some(Edit::File(change)) => index.change(number, change),
            Some(Edit::Patch(patch)) => patch.confirmed(index, number, &details["summary"]),
            None => {}
        },
        _ => {}
    }
}

/// Extracts the current operation's original input and result again on expansion to exclude other
/// tools from the same reply.
pub(super) fn parts(block: &Value, result: Option<&Value>, step: &Step) -> Vec<Part> {
    let mut out = Vec::new();
    let args = &block["arguments"];
    if step.kind == StepKind::Command {
        out.extend(Part::text(PartKind::Command, string(&args["command"])))
    }
    if step.tool.as_ref() == "apply_patch" {
        let kind = if step.status == StepStatus::Done {
            PartKind::Diff
        } else {
            PartKind::Input
        };
        out = patch::parts(string(&args["input"]), kind);
    } else if step.kind == StepKind::Edit && step.status == StepStatus::Done {
        out = diffs(args)
    }
    if out.is_empty() {
        out.extend(Part::text(PartKind::Input, args.to_string()))
    }
    if let Some(msg) = result {
        out.extend(Part::text(PartKind::Output, text(&msg["content"])))
    }
    out
}

/// The `exec` timeout is in seconds. Both the duration in the result and session timestamps are in
/// milliseconds. <https://docs.openclaw.ai/background-process>
pub(super) fn details(
    step: &Step,
    call: &str,
    result: Option<&str>,
    _: &[String],
) -> crate::model::StepDetails {
    use crate::model::{StepDetails, StepFact::*};
    use crate::sessions::facts::{json, mcp, number};
    let row = json(call);
    let args = &row["message"]["content"][step.block]["arguments"];
    let result = result.map(json).unwrap_or_default();
    let data = &result["message"]["details"];
    let mut d = StepDetails::default();
    match step.kind {
        StepKind::Command => {
            d.command(
                &Value::Null,
                data.get("cwd").unwrap_or(&args["workdir"]),
                args["timeout"].as_u64().and_then(|n| n.checked_mul(1000)),
                args["background"] == true || data["status"] == "running",
            );
            if data["timedOut"] == true {
                d.add(TimedOut);
            }
        }
        StepKind::Subagent => {
            d.field(args["agentId"].as_str(), |name| Agent { name });
            d.field(args["model"].as_str(), |name| Model { name });
        }
        StepKind::Mcp => d.field(mcp(&step.tool), |name| Server { name }),
        StepKind::Compaction => d.compact(&Value::Null, &row["tokensBefore"], &row["tokensAfter"]),
        StepKind::Web => {
            if let Some(code) = number(&data["status"]) {
                d.add(Http {
                    code,
                    text: String::new(),
                });
            }
            d.found(number(&data["count"]), None);
        }
        _ => {}
    }
    if data["truncated"] == true {
        d.add(Truncated);
    }
    d
}
