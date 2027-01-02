//! Claude Code records hook results as attachments. Stop can also produce a summary. The event
//! determines the outcome, so the exit code alone isn't conclusive. See
//! <https://code.claude.com/docs/en/hooks#exit-code-output>.

use crate::model::{HookRun, StepKind, StepStatus};
use crate::redact::MASK;
use crate::sessions::{
    Index, Span, Step,
    message::{string, text_step},
};
use crate::sources::text;
use serde_json::Value;

/// Stop attachments and summaries may overlap. Keeps only digests of unmatched commands and retains
/// no output.
#[derive(Default)]
pub(super) struct Stops(std::collections::HashMap<String, Vec<u64>>);

/// Matches an operation by call ID. Successful PostToolBatch hooks lack an ID and attach to the
/// last operation in this turn. Otherwise, consecutive unmatched attachments with the same ID and
/// event share a hook step within the turn.
pub(super) fn record(
    row: &Value,
    when: Option<i64>,
    at: Span,
    index: &mut Index,
    stops: &mut Stops,
) {
    let a = attachment(row);
    let id = string(&a["toolUseID"]);
    let runs = runs(row);
    let Some(first) = runs.first() else {
        return;
    };
    let event = first.event.split(':').next().unwrap_or_default();
    let operation = operation(index, id).or_else(|| {
        let batch = event == "PostToolBatch" && runs.iter().all(|r| r.status == StepStatus::Done);
        let first = index.turns.last().filter(|_| batch)?.first_step;
        index
            .steps
            .iter()
            .rposition(|s| s.kind.is_operation())
            .filter(|n| *n >= first)
    });
    if let Some(n) = operation {
        index.steps[n].related.push(at);
    } else {
        let same =
            index.steps.last().is_some_and(|s| {
                s.kind == StepKind::Hook && &*s.call_id == id && &*s.title == event
            }) && index
                .turns
                .last()
                .is_some_and(|t| t.first_step < index.steps.len());
        let n = if same {
            let n = index.steps.len() - 1;
            index.steps[n].related.push(at);
            n
        } else {
            let mut step = Step::new(StepKind::Hook, event, when, at);
            step.call_id = id.into();
            step.has_content = true;
            index.step(step)
        };
        let step = &mut index.steps[n];
        for run in &runs {
            if run.status != StepStatus::Done && step.status != StepStatus::Failed {
                step.status = run.status;
                step.exit_code = run.exit_code;
            }
        }
        step.duration = if !same && runs.len() == 1 {
            first.duration
        } else {
            None
        };
    }
    let summary = row["subtype"] == "stop_hook_summary";
    let mut seen = if summary {
        stops.0.remove(id).unwrap_or_default()
    } else {
        Vec::new()
    };
    for run in runs {
        if run.event == "Stop" && !id.is_empty() {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            run.command.hash(&mut hash);
            let key = hash.finish();
            if !summary {
                stops.0.entry(id.to_owned()).or_default().push(key);
            } else if let Some(i) = seen.iter().position(|k| *k == key) {
                seen.remove(i);
                continue;
            }
        }
        index.hook(&run.event, &run.command, run.status);
    }
}

/// Additional text from a hook for the user or agent. Attaches it to the matching operation's hooks
/// or shows it as a separate notice if there's no match.
pub(super) fn message(row: &Value, when: Option<i64>, at: Span, index: &mut Index) {
    if let Some(n) = operation(index, string(&row["toolUseID"])) {
        index.steps[n].related.push(at);
        return;
    }
    let text = words(row);
    if text.is_empty() {
        return;
    }
    let sensitive = text::names_sensitive(string(&row["command"]));
    let shown = if sensitive { MASK } else { &text };
    let mut step = text_step(StepKind::Notice, shown, when, at, 0);
    step.sensitive = sensitive;
    index.step(step);
}

/// The additional text can be a single string or a list of strings.
pub(super) fn words(row: &Value) -> String {
    let one = |value: &Value| match value {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        value => string(value).to_owned(),
    };
    let text = one(&row["content"]);
    if text.is_empty() {
        one(&row["message"])
    } else {
        text
    }
}

/// The operation with the given call ID.
fn operation(index: &Index, id: &str) -> Option<usize> {
    index
        .steps
        .iter()
        .rposition(|s| !id.is_empty() && s.kind.is_operation() && &*s.call_id == id)
}

/// Attachments and system summaries store fields at different levels.
fn attachment(row: &Value) -> &Value {
    row.get("attachment").unwrap_or(row)
}

/// Reconstructs hook results from the same location. Sends output to the interface only when the
/// user expands the step.
pub(super) fn runs(row: &Value) -> Vec<HookRun> {
    let a = attachment(row);
    if row["subtype"] == "stop_hook_summary" {
        return summary(row);
    }
    let status = match string(&a["type"]) {
        "hook_success" | "hook_system_message" | "hook_additional_context" => StepStatus::Done,
        "hook_blocking_error" | "hook_stopped_continuation" => StepStatus::Denied,
        "hook_non_blocking_error" | "hook_error_during_execution" => StepStatus::Failed,
        "hook_cancelled" => StepStatus::Interrupted,
        _ => return vec![],
    };
    let event = a["hookName"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| string(&a["hookEvent"]));
    let mut run = run(a, event, status);
    let mut output = Vec::new();
    for v in [
        &a["stdout"],
        &a["stderr"],
        &a["content"],
        &a["blockingError"]["blockingError"],
        &a["error"],
        &a["reason"],
    ] {
        if let Some(s) = v.as_str().filter(|s| !s.trim().is_empty())
            && !output.contains(&s)
        {
            output.push(s);
        }
    }
    run.output = output.join("\n");
    if run.output.is_empty() {
        run.output = words(a);
    }
    vec![run]
}

/// Reads one command and its timing. Leaves the exit code blank if absent.
fn run(value: &Value, event: &str, status: StepStatus) -> HookRun {
    HookRun {
        event: event.into(),
        command: value["command"]
            .as_str()
            .or(value["blockingError"]["command"].as_str())
            .or(value.as_str())
            .unwrap_or_default()
            .into(),
        status,
        exit_code: value["exitCode"].as_i64().and_then(|c| c.try_into().ok()),
        duration: value["durationMs"].as_u64(),
        output: String::new(),
    }
}

/// Summary errors may be plain text. Match them by `failedHookErrorIndexes`, or by position when no
/// indexes are given and the command and error counts agree.
fn summary(row: &Value) -> Vec<HookRun> {
    let infos = row["hookInfos"].as_array().map_or(&[][..], Vec::as_slice);
    let errors = row["hookErrors"].as_array().map_or(&[][..], Vec::as_slice);
    let failed = row["failedHookErrorIndexes"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let mut runs = Vec::new();
    for (i, info) in infos.iter().enumerate() {
        let error = failed
            .iter()
            .position(|v| v.as_u64() == Some(i as u64))
            .or_else(|| (infos.len() == errors.len() && failed.is_empty()).then_some(i));
        let status = if row["preventedContinuation"] == true && infos.len() == 1 {
            StepStatus::Denied
        } else if error.is_some() || info["succeeded"] == false {
            StepStatus::Failed
        } else {
            StepStatus::Done
        };
        let mut hook = run(info, "Stop", status);
        hook.output = error
            .and_then(|n| errors.get(n)?.as_str())
            .or_else(|| {
                (infos.len() == 1)
                    .then(|| row["stopReason"].as_str())
                    .flatten()
            })
            .unwrap_or_default()
            .into();
        runs.push(hook);
    }
    runs
}

/// The Stop summary gives the complete command order, and attachments supply the output. Pairs
/// repeated commands one by one in order of appearance.
pub(super) fn append(all: &mut Vec<HookRun>, row: &Value) {
    if row["subtype"] != "stop_hook_summary" || string(&row["toolUseID"]).is_empty() {
        all.extend(runs(row));
        return;
    }
    let mut details = std::mem::take(all);
    for mut run in runs(row) {
        if let Some(i) = details
            .iter()
            .position(|d| d.event == "Stop" && d.command == run.command)
        {
            let attachment = details.remove(i);
            run.duration = run.duration.or(attachment.duration);
            run.exit_code = attachment.exit_code.or(run.exit_code);
            if !attachment.output.is_empty() {
                run.output = attachment.output;
            }
            if attachment.status != StepStatus::Done {
                run.status = attachment.status;
            }
        }
        all.push(run);
    }
    all.extend(details);
}
