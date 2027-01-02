//! Antigravity encodes tool arguments separately as JSON. Results can appear in a step named after
//! the tool or in a generic step.

use super::reader::Reader;
use crate::model::{PartKind, StepKind, StepStatus};
use crate::sessions::{
    Index, Part, Span, Step,
    index::Change,
    message::{change, elapsed, replacement, string},
};
use serde_json::Value;
use std::borrow::Cow;

/// An argument may be a quoted JSON string.
fn argument<'a>(args: &'a Value, names: &[&str]) -> Cow<'a, str> {
    let value = names
        .iter()
        .find_map(|name| args[*name].as_str())
        .unwrap_or_default();
    if value.starts_with('"')
        && let Ok(text) = serde_json::from_str::<String>(value)
    {
        return Cow::Owned(text);
    }
    Cow::Borrowed(value)
}

/// Maps tool names to their main input parameters. Recognizes names from both before and after the
/// change in version 1.6.
pub(in crate::tools::antigravity) fn operation(name: &str) -> (StepKind, &'static [&'static str]) {
    match name {
        "run_command" => (StepKind::Command, &["CommandLine", "command"]),
        "read_file" | "view_file" | "list_dir" => (
            StepKind::Read,
            &["Path", "AbsolutePath", "DirectoryPath", "FilePath", "path"],
        ),
        "grep_search" | "find_by_name" => {
            (StepKind::Search, &["Query", "Pattern", "query", "pattern"])
        }
        "write_file"
        | "edit_file"
        | "write_to_file"
        | "replace_file_content"
        | "multi_replace_file_content" => (StepKind::Edit, EDITED),
        "search_web" | "read_url_content" => (StepKind::Web, &["query", "Url"]),
        "invoke_subagent" | "run_subagent" => {
            (StepKind::Subagent, &["Role", "Prompt", "Task", "prompt"])
        }
        "call_mcp_tool" | "list_resources" | "read_resource" => {
            (StepKind::Mcp, &["ToolName", "Uri", "ServerName"])
        }
        _ if name.starts_with("mcp_") => (StepKind::Mcp, &["toolSummary"]),
        _ => (StepKind::Other, &["toolSummary"]),
    }
}

/// The file being edited.
const EDITED: &[&str] = &["Path", "TargetFile", "FilePath", "path"];

/// Records each call's position and updates the corresponding step when the result arrives.
pub(super) fn calls(
    reader: &mut Reader,
    row: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
) {
    for (block, call) in row["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let tool = string(&call["name"]);
        let (kind, fields) = operation(tool);
        let title = argument(&call["args"], fields);
        let mut step = Step::new(kind, if title.is_empty() { tool } else { &title }, time, at);
        step.tool = tool.into();
        if kind == StepKind::Subagent {
            for name in agents(&call["args"]) {
                step.used.push((
                    crate::model::UsedKind::Subagent,
                    crate::redact::mask(&crate::sessions::excerpt::keep(&name)).into(),
                ));
            }
        }
        if kind == StepKind::Mcp {
            step.uses(
                crate::model::UsedKind::McpServer,
                &argument(&call["args"], &["ServerName"]),
            );
        }
        step.block = block;
        step.status = StepStatus::Unfinished;
        step.has_content = true;
        step.call_id = index.steps.len().to_string().into();
        let edit = (kind == StepKind::Edit && !title.is_empty()).then(|| {
            let mut edit = Change {
                path: title.into_owned(),
                ..Default::default()
            };
            for hunk in diffs(call).iter().filter_map(change) {
                edit.added = edit.added.saturating_add(hunk.added);
                edit.removed = edit.removed.saturating_add(hunk.removed);
            }
            edit
        });
        reader.pending.push((index.step(step), edit));
    }
}

/// Reads the final status from the step. Leaves the step unfinished if the result is missing. The
/// log records a permission denial as an error and gives the reason in the description.
pub(super) fn status(row: &Value) -> StepStatus {
    match string(&row["status"]) {
        "DONE" => StepStatus::Done,
        "ERROR" if string(&row["error"]).starts_with("permission check failed") => {
            StepStatus::Denied
        }
        "ERROR" | "FAILED" | "INVALID" => StepStatus::Failed,
        "CANCELED" | "CANCELLED" | "INTERRUPTED" => StepStatus::Interrupted,
        "DENIED" | "REJECTED" => StepStatus::Denied,
        _ => StepStatus::Unfinished,
    }
}

/// Matches generic steps in call order. Shows a command's exit code only when the result explicitly
/// includes it.
pub(super) fn finish(
    reader: &mut Reader,
    row: &Value,
    time: Option<i64>,
    at: Span,
    index: &mut Index,
) -> bool {
    let kind = string(&row["type"]);
    let Some(slot) = reader
        .pending
        .iter()
        .position(|(n, _)| kind == "GENERIC" || index.steps[*n].tool.eq_ignore_ascii_case(kind))
    else {
        return false;
    };
    let state = status(row);
    if state == StepStatus::Unfinished {
        return true;
    }
    let (number, edit) = reader.pending.remove(slot);
    let step = &mut index.steps[number];
    step.result = Some(at);
    step.duration = elapsed(step.time, time);
    step.status = state;
    let key = step.call_id.clone();
    if step.kind == StepKind::Command {
        step.exit_code = row["exit_code"]
            .as_i64()
            .and_then(|code| code.try_into().ok())
            .or_else(|| {
                string(&row["content"])
                    .lines()
                    .find_map(|line| line.strip_prefix("Exit code: ")?.trim().parse().ok())
            });
        if step.exit_code.is_some_and(|code| code != 0) {
            step.status = StepStatus::Failed
        }
    }
    if step.tool.as_ref() == "ask_question" {
        reader.question = step.status == StepStatus::Done
    }
    if step.status == StepStatus::Done
        && let Some(edit) = edit
    {
        index.change(number, edit);
    }
    index.finished(&key);
    true
}

/// Reconstructs edit snippets only when the record gives both the original and replacement text.
/// Counts every line as new when the tool writes the entire file.
fn diffs(call: &Value) -> Vec<Part> {
    let args = &call["args"];
    let path = argument(args, EDITED);
    // Use the path to tell whether the arguments were encoded twice. The content itself may start
    // with a quote.
    let encoded = EDITED
        .iter()
        .filter_map(|name| args[*name].as_str())
        .any(|path| path.starts_with('"'));
    let text = |item: &Value, names: &[&str]| {
        let name = names.iter().find(|name| item[**name].is_string())?;
        Some(match encoded {
            true => argument(item, &[name]).into_owned(),
            false => string(&item[*name]).to_owned(),
        })
    };
    if let Some(content) = text(args, &["Content"]) {
        return vec![replacement(&path, "", &content)];
    }
    let chunks = argument(args, &["ReplacementChunks"]);
    let parsed = serde_json::from_str::<Value>(&chunks).ok();
    let changes = parsed.as_ref().or_else(|| {
        ["Edits", "ReplacementChunks"]
            .iter()
            .find_map(|name| args.get(*name))
    });
    changes
        .and_then(Value::as_array)
        .map_or_else(|| std::slice::from_ref(args), Vec::as_slice)
        .iter()
        .filter_map(|item| {
            Some(replacement(
                &path,
                &text(item, &["Target", "TargetContent"])?,
                &text(item, &["Replacement", "ReplacementContent"])?,
            ))
        })
        .collect()
}

/// Removes leading `Created At` and `Completed At` lines when present. The step already shows those
/// times as a timestamp and duration.
fn output(result: &Value) -> &str {
    let mut text = string(&result["content"]);
    for label in ["Created At: ", "Completed At: "] {
        if text.starts_with(label) {
            text = text.split_once('\n').map_or("", |(_, rest)| rest);
        }
    }
    text
}

/// Looks up arguments by block index when the step expands and shows only the corresponding result.
pub(super) fn parts(row: &Value, result: Option<&Value>, step: &Step) -> Vec<Part> {
    let call = &row["tool_calls"][step.block];
    let mut out = Vec::new();
    if step.kind == StepKind::Command {
        out.extend(Part::text(
            PartKind::Command,
            argument(&call["args"], operation(&step.tool).1),
        ));
    } else if step.kind == StepKind::Edit && step.status == StepStatus::Done {
        out = diffs(call)
    }
    if out.is_empty() {
        out.extend(Part::text(PartKind::Input, call["args"].to_string()))
    }
    if let Some(result) = result {
        let (text, error) = (output(result), string(&result["error"]));
        out.extend(Part::text(PartKind::Output, text));
        if !text.contains(error) {
            out.extend(Part::text(PartKind::Output, error));
        }
    }
    out
}

/// WaitMsBeforeAsync controls only when execution becomes asynchronous. It sets no timeout. See
/// <https://antigravity.google/docs/hooks/>.
pub(super) fn details(
    step: &Step,
    call: &str,
    _: Option<&str>,
    _: &[String],
) -> crate::model::StepDetails {
    use crate::model::{StepDetails, StepFact::*};
    use crate::sessions::facts::json;
    let row = json(call);
    let args = &row["tool_calls"][step.block]["args"];
    let mut d = StepDetails::default();
    d.field(Some(&argument(args, &["toolSummary"])), |text| Purpose {
        text,
    });
    match step.kind {
        StepKind::Command => {
            d.field(Some(&argument(args, &["Cwd"])), |path| Folder { path });
            if args["IsDaemon"] == true || args["IsDaemon"] == "true" {
                d.add(Background);
            }
        }
        StepKind::Subagent => {
            for name in agents(args) {
                d.add(Agent { name });
            }
        }
        StepKind::Mcp => d.field(Some(&argument(args, &["ServerName"])), |name| Server {
            name,
        }),
        _ => {}
    }
    d
}

/// The current format can launch several kinds of subagents at once. The old format gives the role
/// only at the top level.
fn agents(args: &Value) -> Vec<String> {
    let specs = &args["Subagents"];
    let parsed = specs.as_str().map(crate::sessions::facts::json);
    if let Some(list) = parsed.as_ref().unwrap_or(specs).as_array() {
        list.iter()
            .filter_map(|v| v["TypeName"].as_str().map(String::from))
            .collect()
    } else {
        let name = argument(args, &["TypeName", "Role"]);
        if name.is_empty() {
            vec![]
        } else {
            vec![name.into_owned()]
        }
    }
}
