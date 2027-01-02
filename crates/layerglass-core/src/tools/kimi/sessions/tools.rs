//! Links tool calls, approvals and tool replies with the same ID. Only completed edits appear in
//! the change list.

use super::reader::{Reader, message, words};
use crate::model::{PartKind, Speaker, StepKind, StepStatus};
use crate::sessions::{
    Index, Part, Span, Step,
    message::{change, elapsed, replacement, string, text},
};
use serde_json::Value;
use std::borrow::Cow;

/// Tool arguments may still be a JSON string when the model returns them.
pub(super) fn arguments(call: &Value) -> Cow<'_, Value> {
    match call["arguments"]
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
    {
        Some(v) => Cow::Owned(v),
        None => Cow::Borrowed(&call["arguments"]),
    }
}

/// Reconstructs only replacements explicitly specified in the arguments. Whole-file writes provide
/// no previous content.
fn edit(tool: &str, args: &Value) -> Option<Part> {
    let path = args["path"].as_str()?;
    match tool {
        "Edit" => Some(replacement(
            path,
            args["old_string"].as_str()?,
            args["new_string"].as_str()?,
        )),
        "Write" => Some(replacement(path, "", args["content"].as_str()?)),
        _ => None,
    }
}

/// One reply can make several calls at once. Uses the block index to retrieve arguments when
/// expanding a call.
pub(super) fn calls(
    reader: &mut Reader,
    msg: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
    display_only: bool,
) {
    let Some(calls) = msg["toolCalls"].as_array() else {
        return;
    };
    for (block, call) in calls.iter().enumerate() {
        let id = string(&call["id"]);
        if !id.is_empty()
            && let Some(n) = reader.calls.get(id)
        {
            let step = &mut index.steps[*n];
            if step.display_only && !display_only {
                step.related.push(step.call);
                step.call = at;
                step.block = block;
                step.display_only = false;
            } else {
                step.related.push(at);
            }
            continue;
        }
        let tool = string(&call["name"]);
        let args = arguments(call);
        let (kind, key) = match tool {
            "Bash" => (StepKind::Command, "command"),
            "Read" => (StepKind::Read, "path"),
            "Edit" | "Write" => (StepKind::Edit, "path"),
            "Grep" | "Glob" => (StepKind::Search, "pattern"),
            "Agent" => (StepKind::Subagent, "description"),
            "WebFetch" => (StepKind::Web, "url"),
            "WebSearch" => (StepKind::Web, "query"),
            _ if tool.starts_with("mcp__") => (StepKind::Mcp, ""),
            _ => (StepKind::Other, ""),
        };
        let mut step = Step::new(kind, args[key].as_str().unwrap_or(tool), time, at);
        step.tool = tool.into();
        step.display_only = display_only;
        step.block = block;
        step.has_content = true;
        step.status = StepStatus::Unfinished;
        step.call_id = string(&call["id"]).into();
        if let Some(change) = edit(tool, &args).as_ref().and_then(change) {
            reader.edits.insert(step.call_id.to_string(), change);
        }
        if let Some(name) = crate::sessions::facts::mcp(tool) {
            step.uses(crate::model::UsedKind::McpServer, name);
        }
        if tool == "Skill" {
            step.uses(crate::model::UsedKind::Skill, string(&args["skill"]));
        }
        if !id.is_empty() {
            reader.calls.insert(id.into(), index.steps.len());
        }
        index.step(step);
    }
}

/// The subagent start event is recorded before the tool returns.
pub(super) fn spawn(row: &Value, time: Option<i64>, at: Span, index: &mut Index) {
    let Some(id) = row["subagentId"].as_str() else {
        return;
    };
    let mut child = Step::new(StepKind::Subagent, string(&row["subagentName"]), time, at);
    let matching = index.steps.iter_mut().rev().find(|step| {
        step.kind == StepKind::Subagent
            && step.child.is_none()
            && step.status == StepStatus::Unfinished
            && row["toolCallId"]
                .as_str()
                .is_none_or(|c| c == &*step.call_id)
    });
    if let Some(step) = matching {
        step.uses(crate::model::UsedKind::Subagent, &child.title);
        step.related.push(at);
        step.child = Some(id.into())
    } else {
        child.child = Some(id.into());
        child.has_content = true;
        child.status = StepStatus::Unfinished;
        child.uses(
            crate::model::UsedKind::Subagent,
            string(&row["subagentName"]),
        );
        index.step(child);
    }
}

/// Text entered in response to a question or when rejecting an action counts as the user's answer.
/// A rejection doesn't mean execution failed.
pub(super) fn interaction(
    reader: &mut Reader,
    row: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
) {
    let id = string(&row["id"]);
    if row["type"] == "interaction.request" {
        if let Some(call) = row["toolCallId"]
            .as_str()
            .or(row["request"]["toolCallId"].as_str())
            .or(row["tags"]["toolCallId"].as_str())
            .or(row["payload"]["toolCallId"].as_str())
        {
            reader.interactions.insert(id.to_string(), call.to_string());
        }
        return;
    }
    let call = reader.interactions.remove(id);
    if matches!(
        string(&row["response"]["decision"]),
        "rejected" | "cancelled"
    ) && let Some(call) = call
        && let Some(number) = index.finished(&call)
    {
        reader.edits.remove(&call);
        let step = &mut index.steps[number];
        step.status = StepStatus::Denied;
        step.duration = elapsed(step.time, time);
        step.result = Some(at);
    }
    let answer = words(row);
    if !answer.is_empty() {
        index.turn(Speaker::Answer, &answer, time, at)
    }
}

/// Without a structured exit code, reads only the execution status Bash explicitly reports.
pub(super) fn result(
    reader: &mut Reader,
    row: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
) {
    let msg = message(row);
    let id = string(&msg["toolCallId"]);
    let Some(number) = index.finished(id) else {
        return;
    };
    let step = &mut index.steps[number];
    let output = text(&msg["content"]);
    let note = string(&msg["note"]);
    step.duration = step
        .duration
        .or(msg["durationMs"].as_u64())
        .or_else(|| elapsed(step.time, time));
    if step.kind == StepKind::Command {
        step.exit_code = note
            .strip_prefix("Command failed with exit code: ")
            .and_then(|code| code.trim_end_matches('.').parse().ok())
            .or_else(|| {
                output
                    .strip_prefix("Process exited with code ")
                    .and_then(|code| code.trim().parse().ok())
            })
            .or(step.exit_code);
    }
    step.status = if note == "Interrupted by user" {
        StepStatus::Interrupted
    } else if msg["isError"] == true
        || row["message"]["isError"] == true
        || step.exit_code.is_some_and(|v| v != 0)
    {
        StepStatus::Failed
    } else {
        StepStatus::Done
    };
    step.result = Some(at);
    if let Some(change) = reader.edits.remove(id)
        && step.status == StepStatus::Done
    {
        index.change(number, change)
    }
}

/// Expands tool arguments and actual output. Excludes rejected edits from diffs of written changes.
pub(super) fn parts(step: &Step, msg: &Value, result: Option<&Value>) -> Vec<Part> {
    let args = arguments(&msg["toolCalls"][step.block]);
    if step.kind == StepKind::Command && args.is_null() {
        return Part::text(PartKind::Command, &*step.title)
            .into_iter()
            .collect();
    }
    let mut parts = Vec::new();
    if step.kind == StepKind::Command {
        parts.extend(Part::text(PartKind::Command, string(&args["command"])))
    } else if step.status == StepStatus::Done
        && let Some(diff) = edit(&step.tool, &args)
    {
        parts.push(diff)
    } else if !args.is_null() {
        parts.extend(Part::text(PartKind::Input, args.to_string()))
    }
    if let Some(row) = result {
        parts.extend(Part::text(PartKind::Output, words(row)))
    }
    parts
}
