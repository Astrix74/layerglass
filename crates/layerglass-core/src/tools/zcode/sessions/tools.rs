//! ZCode saves tool input, output, and separate display data. Edits use only the actual diff from
//! the display data.

use crate::model::{PartKind, Speaker, StepKind, StepStatus};
use crate::sessions::{
    Index, Part, Span, Step,
    index::Change,
    message::{elapsed, string},
};
use serde_json::Value;

/// After the interaction ends, ZCode stores the user's answers with the tool input.
pub(super) fn answer(row: &Value) -> Option<String> {
    if row["tool"] != "AskUserQuestion" {
        return None;
    }
    let input = &row["state"]["input"];
    let answers = input["answers"].as_object()?;
    let questions = input["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| q["question"].as_str());
    let mut seen = std::collections::HashSet::new();
    let mut words = Vec::new();
    for question in questions.chain(answers.keys().map(String::as_str)) {
        if seen.insert(question)
            && let Some(answer) = answers.get(question).and_then(Value::as_str)
        {
            words.push(answer);
            if let Some(notes) = input["annotations"][question]["notes"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                words.push(notes);
            }
        }
    }
    let value = words.join("\n");
    (!value.is_empty()).then_some(value)
}

/// Tool output may be a serialized result or just the text sent to the model.
fn output(state: &Value) -> Value {
    serde_json::from_str(string(&state["output"])).unwrap_or_default()
}

/// When a command fails, the text sent to the model may also list the exit code separately.
fn exit_code(state: &Value, result: &Value) -> Option<i32> {
    if let Some(code) = result["exitCode"].as_i64() {
        return code.try_into().ok();
    }
    [
        &state["error"],
        &state["metadata"]["modelContent"],
        &state["output"],
    ]
    .into_iter()
    .find_map(|s| {
        s.as_str()?
            .lines()
            .next()?
            .strip_prefix("Exit code ")?
            .parse()
            .ok()
    })
}

/// The runner forms the child session ID by adding a fixed prefix to the agent ID.
fn child(state: &Value, result: &Value) -> Option<Box<str>> {
    let id = result["agentId"].as_str().or_else(|| {
        string(&state["output"])
            .lines()
            .find_map(|s| s.strip_prefix("agentId: ")?.split_whitespace().next())
    })?;
    Some(format!("sess_subagent_{id}").into())
}

/// A tool can report failure even when its status is complete.
fn status(state: &Value, code: Option<i32>) -> StepStatus {
    let error = string(&state["error"]);
    match string(&state["status"]) {
        "error" if error.starts_with("Permission denied:") => StepStatus::Denied,
        "error" if error == "Turn was cancelled." => StepStatus::Interrupted,
        "error" => StepStatus::Failed,
        "completed"
            if state["metadata"]["providerIsError"] == true || code.is_some_and(|c| c != 0) =>
        {
            StepStatus::Failed
        }
        "completed" => StepStatus::Done,
        _ => StepStatus::Unfinished,
    }
}

/// Chooses a title by call type. Counts lines added and removed per file only for successful edits.
pub(super) fn record(row: &Value, time: Option<i64>, at: Span, index: &mut Index) {
    let tool = string(&row["tool"]);
    let state = &row["state"];
    let args = &state["input"];
    let display = &state["metadata"]["display"];
    let (kind, key) = match tool {
        "Bash" => (StepKind::Command, "command"),
        "Read" => (StepKind::Read, "file_path"),
        "Edit" | "Write" | "MultiEdit" | "ApplyPatch" => (StepKind::Edit, "file_path"),
        "Glob" | "Grep" => (StepKind::Search, "pattern"),
        "Agent" | "Task" => (StepKind::Subagent, "description"),
        "WebSearch" => (StepKind::Web, "query"),
        "WebFetch" => (StepKind::Web, "url"),
        _ if tool.starts_with("mcp__") => (StepKind::Mcp, ""),
        _ => (StepKind::Other, ""),
    };
    let path = display["filePath"].as_str().or(args[key].as_str());
    let mut step = Step::new(kind, path.unwrap_or(tool), time, at);
    step.tool = tool.into();
    match tool {
        "Skill" => step.uses(crate::model::UsedKind::Skill, string(&args["skill"])),
        "Agent" | "Task" => step.uses(
            crate::model::UsedKind::Subagent,
            string(&args["subagent_type"]),
        ),
        _ => {
            if let Some(name) = crate::sessions::facts::mcp(tool) {
                step.uses(crate::model::UsedKind::McpServer, name);
            }
        }
    }
    step.has_content = true;
    let end = state["time"]["end"].as_i64();
    step.duration = row["measurement"]["durationMs"]
        .as_u64()
        .or_else(|| elapsed(time, end));
    if kind == StepKind::Command {
        step.exit_code = row["measurement"]["exitCode"]
            .as_i64()
            .and_then(|v| v.try_into().ok())
            .or_else(|| exit_code(state, &output(state)))
    }
    if kind == StepKind::Subagent {
        step.child = child(state, &output(state))
    }
    step.status = status(state, step.exit_code);
    let done = step.status == StepStatus::Done;
    let number = index.step(step);
    if done
        && kind == StepKind::Edit
        && let Some(path) = path
    {
        let count = |key: &str| {
            display[key]
                .as_u64()
                .and_then(|n| n.try_into().ok())
                .unwrap_or_default()
        };
        index.change(
            number,
            Change {
                path: path.to_owned(),
                added: count("additions"),
                removed: count("deletions"),
                ..Default::default()
            },
        );
    }
    if done && let Some(value) = answer(row) {
        index.turn(Speaker::Answer, &value, end, at)
    }
}

/// Reconstructs a unified diff with line numbers without inferring the original text from disk.
fn diff(display: &Value) -> Option<Part> {
    let mut text = String::new();
    for hunk in display["structuredPatch"].as_array()? {
        text.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk["oldStart"], hunk["oldLines"], hunk["newStart"], hunk["newLines"]
        ));
        for line in hunk["lines"].as_array()?.iter().filter_map(Value::as_str) {
            text.push_str(line);
            text.push('\n');
        }
    }
    (!text.is_empty()).then(|| Part {
        kind: PartKind::Diff,
        shortened: false,
        file: display["filePath"].as_str().map(String::from),
        renamed_from: None,
        text,
    })
}

/// Expands call arguments, output, or the reason for failure.
pub(super) fn parts(row: &Value, step: &Step) -> Vec<Part> {
    let state = &row["state"];
    let mut out = Vec::new();
    if step.kind == StepKind::Command {
        out.extend(Part::text(
            PartKind::Command,
            string(&state["input"]["command"]),
        ))
    } else if step.kind == StepKind::Edit && step.status == StepStatus::Done {
        out.extend(diff(&state["metadata"]["display"]))
    }
    if out.is_empty() {
        out.extend(Part::text(PartKind::Input, state["input"].to_string()))
    }
    out.extend(Part::text(PartKind::Output, string(&state["output"])));
    out.extend(Part::text(PartKind::Output, string(&state["error"])));
    out
}

/// Compaction boundaries can appear in standalone blocks or alongside timeline events.
pub(super) fn details(
    step: &Step,
    call: &str,
    _: Option<&str>,
    _: &[String],
) -> crate::model::StepDetails {
    use crate::model::{StepDetails, StepFact::*};
    use crate::sessions::facts::{json, mcp, number};
    let row = json(call);
    let mut d = StepDetails::default();
    let state = &row["state"];
    let args = &state["input"];
    let meta = &state["metadata"];
    if row["measurement"]["truncated"] == 1
        || meta["display"]["truncated"] == true
        || meta["truncated"] == true
    {
        d.add(Truncated);
    }
    if let Some(bytes) = row["measurement"]["bytes"].as_u64() {
        d.add(Size { bytes });
    }
    match step.kind {
        StepKind::Command => d.command(
            &args["description"],
            &args["cwd"],
            args["timeout"].as_u64(),
            args["run_in_background"] == true,
        ),
        StepKind::Subagent => {
            d.field(args["subagent_type"].as_str(), |name| Agent { name });
            d.field(args["model"].as_str(), |name| Model { name });
            if args["run_in_background"] == true {
                d.add(Background);
            }
        }
        StepKind::Mcp => d.field(mcp(&step.tool), |name| Server { name }),
        StepKind::Compaction => {
            let boundary = row.get("compactBoundary").unwrap_or(&row);
            d.compact(
                boundary.get("trigger").unwrap_or(&row["trigger"]),
                &boundary["preCompactTokenCount"],
                boundary
                    .get("truePostCompactTokenCount")
                    .unwrap_or(&boundary["postCompactTokenCount"]),
            );
        }
        StepKind::ServiceError => {
            if let Some(attempt) = number(&row["attempt"]) {
                d.add(Retry {
                    attempt,
                    limit: None,
                });
            }
        }
        _ => {}
    }
    d
}
