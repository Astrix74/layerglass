//! Arguments, status, results, and diffs of actual writes for OpenCode tool calls.

use crate::model::{PartKind, Speaker, StepKind, StepStatus};
use crate::sessions::{
    Index, Part, Span, Step,
    index::Change,
    message::{elapsed, replacement, string, text},
};
use serde_json::Value;

/// Each answer to a multiple-choice question is a list of strings.
pub(super) fn answer(row: &Value) -> Option<String> {
    if row["name"] != "question" {
        return None;
    }
    let answers = row["state"]["metadata"]["answers"].as_array()?;
    let text = answers
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

/// OpenCode stores shell commands run directly by users as messages and tool calls made by the
/// model as message blocks.
fn fields(row: &Value) -> (&str, &Value, &Value, &Value) {
    if row["type"] == "shell" {
        return ("shell", row, row, row);
    }
    let state = &row["state"];
    (
        string(&row["name"]),
        &state["input"],
        state,
        &state["metadata"],
    )
}

/// Even when the tool call completes, the command may have timed out or been stopped by the user.
fn outcome<'a>(state: &'a Value, meta: &'a Value) -> &'a str {
    if meta["interrupted"] == true || matches!(string(&meta["status"]), "killed" | "interrupted") {
        "interrupted"
    } else if meta["timeout"] == true || meta["status"] == "timeout" {
        "timeout"
    } else {
        string(&state["status"])
    }
}

/// Uses the exit code to determine whether a direct command succeeded. For tool calls, also
/// distinguishes rejection from failure.
fn status(state: &Value, outcome: &str, exit: Option<i32>) -> StepStatus {
    match outcome {
        "completed" | "exited" if exit.is_some_and(|code| code != 0) => StepStatus::Failed,
        "completed" | "exited" => StepStatus::Done,
        "interrupted" | "cancelled" | "killed" => StepStatus::Interrupted,
        "error" if string(&state["error"]["message"]).starts_with("Permission denied:") => {
            StepStatus::Denied
        }
        "error" | "failed" | "timeout" => StepStatus::Failed,
        _ => StepStatus::Unfinished,
    }
}

/// Derives the step title from the actual input. Uses the tool's per-file addition and deletion
/// counts when available.
pub(super) fn record(row: &Value, n: usize, time: Option<i64>, at: Span, index: &mut Index) {
    let (tool, args, state, meta) = fields(row);
    let (kind, key) = match tool {
        "shell" => (StepKind::Command, "command"),
        "read" => (StepKind::Read, "path"),
        "edit" | "patch" | "write" => (StepKind::Edit, "path"),
        "grep" | "glob" => (StepKind::Search, "pattern"),
        "webfetch" => (StepKind::Web, "url"),
        "websearch" => (StepKind::Web, "query"),
        "subagent" => (StepKind::Subagent, "description"),
        _ if tool.starts_with("mcp.") => (StepKind::Mcp, ""),
        _ => (StepKind::Other, ""),
    };
    let title = args[key]
        .as_str()
        .or(meta["files"][0]["file"].as_str())
        .unwrap_or(tool);
    let outcome = if kind == StepKind::Command {
        outcome(state, meta)
    } else {
        string(&state["status"])
    };
    let mut step = if outcome == "timeout" {
        Step::new(kind, &format!("{outcome} · {title}"), time, at)
    } else {
        Step::new(kind, title, time, at)
    };
    step.tool = tool.into();
    match tool {
        "skill" => {
            if let Some(name) = meta["name"].as_str().or(args["name"].as_str()) {
                step.uses(crate::model::UsedKind::Skill, name);
            }
        }
        "subagent" => {
            if let Some(name) = args["agent"].as_str().or(args["subagent_type"].as_str()) {
                step.uses(crate::model::UsedKind::Subagent, name);
            }
        }
        _ => {
            if let Some(name) = server(tool) {
                step.uses(crate::model::UsedKind::McpServer, name);
            }
        }
    }
    step.block = n;
    step.has_content = true;
    step.exit_code = meta["exit"].as_i64().and_then(|code| code.try_into().ok());
    step.status = status(state, outcome, step.exit_code);
    let finished = row["time"]["completed"].as_i64();
    step.duration = elapsed(time, finished);
    if kind == StepKind::Subagent {
        step.child = meta["sessionID"].as_str().map(Into::into)
    }
    let done = step.status == StepStatus::Done;
    let number = index.step(step);
    if done && let Some(value) = answer(row) {
        index.turn_at(Speaker::Answer, &value, finished, at, n)
    }
    if done && kind == StepKind::Edit {
        if let Some(files) = meta["files"].as_array() {
            for file in files {
                let Some(path) = file["file"].as_str() else {
                    continue;
                };
                let count = |key: &str| {
                    file[key]
                        .as_u64()
                        .and_then(|v| u32::try_from(v).ok())
                        .unwrap_or_default()
                };
                index.change(
                    number,
                    Change {
                        path: path.to_owned(),
                        added: count("additions"),
                        removed: count("deletions"),
                        created: file["status"] == "added",
                        deleted: file["status"] == "deleted",
                    },
                );
            }
        } else if let Some(path) = args["path"].as_str() {
            index.change(
                number,
                Change {
                    path: path.to_string(),
                    ..Default::default()
                },
            );
        }
    }
}

/// Uses only recorded results for output. For whole-file writes without previous content, shows the
/// full input.
pub(super) fn parts(row: &Value, step: &Step) -> Vec<Part> {
    let (_, args, state, meta) = fields(row);
    let mut out = Vec::new();
    if step.kind == StepKind::Command {
        out.extend(Part::text(PartKind::Command, string(&args["command"])));
    } else if step.status == StepStatus::Done && step.kind == StepKind::Edit {
        for file in meta["files"].as_array().into_iter().flatten() {
            if let Some(patch) = file["patch"].as_str() {
                out.push(Part {
                    kind: PartKind::Diff,
                    shortened: false,
                    file: file["file"].as_str().map(String::from),
                    renamed_from: None,
                    text: patch.to_owned(),
                });
            }
        }
        if out.is_empty()
            && let Some(old) = args["oldString"].as_str()
            && let Some(new) = args["newString"].as_str()
        {
            out.push(replacement(string(&args["path"]), old, new))
        }
    }
    if out.is_empty() {
        out.extend(Part::text(PartKind::Input, args.to_string()))
    }
    if let Some(mut body) = Part::text(PartKind::Output, text(&state["content"])) {
        body.shortened = meta["truncated"] == true;
        out.push(body);
    }
    let output = &state["output"];
    if let Some(mut body) = Part::text(
        PartKind::Output,
        output["output"].as_str().unwrap_or_else(|| string(output)),
    ) {
        body.shortened = output["truncated"] == true;
        out.push(body);
    }
    out.extend(Part::text(
        PartKind::Output,
        string(&state["error"]["message"]),
    ));
    if step.kind == StepKind::Command
        && outcome(state, meta) == "timeout"
        && !out
            .iter()
            .any(|p| p.kind == PartKind::Output && p.text.contains("timeout"))
    {
        out.extend(Part::text(PartKind::Output, "timeout"));
    }
    out
}

/// MCP tool names have separate server and operation components.
fn server(tool: &str) -> Option<&str> {
    Some(tool.strip_prefix("mcp.")?.split_once('.')?.0)
}

/// Embedded tools and standalone blocks share the same result structure.
pub(super) fn details(
    step: &Step,
    call: &str,
    _: Option<&str>,
    _: &[String],
) -> crate::model::StepDetails {
    use crate::model::{StepDetails, StepFact::*};
    use crate::sessions::facts::{json, number};
    let row = json(call);
    let mut d = StepDetails::default();
    if step.kind == StepKind::Compaction {
        d.compact(&row["reason"], &Value::Null, &Value::Null);
    }
    if step.kind == StepKind::ServiceError
        && let Some(attempt) = number(&row["retry"]["attempt"])
    {
        d.add(Retry {
            attempt,
            limit: None,
        });
    }
    if !step.kind.is_operation() {
        return d;
    }
    let value = if row["type"] == "assistant" {
        &row["content"][step.block]
    } else {
        &row
    };
    let (tool, args, state, meta) = fields(value);
    if meta["truncated"] == true || state["output"]["truncated"] == true {
        d.add(Truncated);
    }
    d.field(meta["outputPath"].as_str(), |path| SavedOutput { path });
    match tool {
        "shell" => {
            d.command(
                &args["description"],
                &args["workdir"],
                args["timeout"].as_u64(),
                args["background"] == true || meta["status"] == "background",
            );
            if outcome(state, meta) == "timeout" {
                d.add(TimedOut);
            }
        }
        "grep" => d.found(number(&meta["matches"]), None),
        "glob" => d.found(None, number(&meta["count"])),
        "subagent" => d.field(
            args["agent"].as_str().or(args["subagent_type"].as_str()),
            |name| Agent { name },
        ),
        "execute" => {
            if let Some(count) = number(&meta["toolCalls"])
                .or_else(|| meta["toolCalls"].as_array()?.len().try_into().ok())
            {
                d.add(Operations { count });
            }
        }
        _ => d.field(server(tool), |name| Server { name }),
    }
    d
}
