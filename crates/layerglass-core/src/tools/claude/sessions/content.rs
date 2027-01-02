//! Content shown when a Claude Code step expands. Includes commands and output, file diffs, and
//! full reasoning and replies. Other tools show arguments and results.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use super::records::{Block, Message, Row, blocks, plain, server_error};
use super::tools::{Hunk, Outcome};
use crate::model::{PartKind, StepKind};
use crate::sessions::{Part, Step};

/// Extracts content from the line that starts the call and the line that records its result.
pub(super) fn parts(step: &Step, call: &str, result: Option<&str>) -> Vec<Part> {
    if matches!(step.kind, StepKind::Notice | StepKind::ServiceError) {
        return super::events::parts(call);
    }
    let result = result.and_then(|line| serde_json::from_str::<Row>(line).ok());
    if step.kind == StepKind::Compaction {
        let summary = result.and_then(|row| Some(plain(message(&row)?.content?)));
        return summary
            .and_then(|text| Part::text(PartKind::Prose, text))
            .into_iter()
            .collect();
    }
    let Some(call) = serde_json::from_str::<Row>(call).ok() else {
        return Vec::new();
    };
    let content = message(&call).and_then(|m| m.content);
    let said = content.map(blocks).unwrap_or_default();
    match step.kind {
        StepKind::Thinking | StepKind::Reply => {
            let text = said.get(step.block).and_then(|block| {
                if step.kind == StepKind::Reply {
                    block.text.as_ref()
                } else {
                    block.thinking.as_ref()
                }
            });
            text.and_then(|value| Part::text(PartKind::Prose, value.as_ref()))
                .into_iter()
                .collect()
        }
        _ => {
            let called = said
                .iter()
                .find(|b| b.id.as_ref().is_some_and(|id| *id.0 == *step.call_id));
            let mut out: Vec<_> = called.and_then(|b| input(step, b)).into_iter().collect();
            if let Some(row) = &result {
                out.extend(outcome(step, row));
            }
            out
        }
    }
}

/// The message in a record line.
fn message<'a>(row: &Row<'a>) -> Option<Message<'a>> {
    serde_json::from_str(row.message?.get()).ok()
}

/// The arguments passed to the tool. Shows commands directly. Paths for reads and edits already
/// appear in the title.
fn input(step: &Step, block: &Block) -> Option<Part> {
    /// Extracts the original command from the call's input.
    #[derive(Deserialize)]
    struct Command {
        command: String,
    }
    let written = block.input?.get();
    match step.kind {
        StepKind::Command => {
            let command = serde_json::from_str::<Command>(written).ok()?;
            Part::text(PartKind::Command, command.command)
        }
        StepKind::Edit => None,
        _ => {
            let value: BTreeMap<String, Value> = serde_json::from_str(written).ok()?;
            // If there's only a path or query, the title already shows it.
            if value.len() == 1 && value.values().any(|v| v.as_str() == Some(&step.title)) {
                return None;
            }
            Part::text(PartKind::Input, serde_json::to_string_pretty(&value).ok()?)
        }
    }
}

/// The tool result. Lists diffs first for changed files and shows output for other results.
fn outcome(step: &Step, row: &Row) -> Vec<Part> {
    let result = Outcome::read(row.tool_use_result);
    let mut out: Vec<_> = result
        .diffs()
        .into_iter()
        .filter(|(_, hunks)| !hunks.is_empty())
        .map(|(path, hunks)| diff(path, hunks))
        .collect();
    if let Some((path, text)) = result.written() {
        let text: String = text.lines().map(|line| format!("+{line}\n")).collect();
        out.push(Part::of_file(PartKind::Diff, path, path, text));
    }
    let edited = step.kind == StepKind::Edit && !out.is_empty();
    if !edited
        && let Some(content) = message(row).and_then(|m| m.content)
        && let Some(block) = blocks(content).iter().find(|b| {
            b.tool_use_id
                .as_ref()
                .is_some_and(|id| *id.0 == *step.call_id)
        })
        && let Some(output) = server_error(block).or_else(|| block.content.map(plain))
    {
        out.extend(Part::text(PartKind::Output, output));
    }
    if !edited
        && (step.kind == StepKind::Command || !out.iter().any(|p| p.kind == PartKind::Output))
        && let Some(raw) = row.tool_use_result
    {
        let value = crate::sessions::facts::json(raw.get());
        for v in [
            &value["stdout"],
            &value["stderr"],
            &value["file"]["content"],
        ] {
            let text = crate::sessions::message::string(v);
            if !out
                .iter()
                .any(|p| p.kind == PartKind::Output && p.text.contains(text))
            {
                out.extend(Part::text(PartKind::Output, text));
            }
        }
    }
    out
}

/// Converts to unified diff format.
fn diff(path: &str, hunks: &[Hunk]) -> Part {
    let mut text = String::new();
    for hunk in hunks {
        text += &format!(
            "@@ -{},{} +{},{} @@\n",
            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines
        );
        for line in &hunk.lines {
            text += &line.0;
            text.push('\n');
        }
    }
    Part::of_file(PartKind::Diff, path, path, text)
}

/// Formats the user's answers as "question → answer", one question per line. Returns `None` if
/// there are no answers.
pub(super) fn answers(result: Option<&RawValue>) -> Option<String> {
    /// Collects the answers the user submitted through the tool, grouped by question.
    #[derive(Deserialize)]
    struct Answered {
        #[serde(default)]
        answers: BTreeMap<String, Value>,
    }
    let given: Answered = serde_json::from_str(result?.get()).ok()?;
    let lines: Vec<_> = given
        .answers
        .iter()
        .map(|(question, answer)| match answer.as_str() {
            Some(answer) => format!("{question} → {answer}"),
            None => format!("{question} → {answer}"),
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Unwraps slash commands and terminal input only when they occupy the entire message. Preserves
/// tags the user quotes in ordinary questions.
pub(super) fn command(text: &str) -> Option<String> {
    let mut rest = text;
    let mut name = None;
    let mut args = None;
    let mut message = None;
    let mut format = None;
    while !rest.is_empty() {
        let (tag, body) = rest.strip_prefix('<')?.split_once('>')?;
        let slot = match tag {
            "command-name" => &mut name,
            "command-args" => &mut args,
            "command-message" => &mut message,
            "skill-format" => &mut format,
            "bash-input" if rest == text => {
                let (input, end) = body.split_once("</bash-input>")?;
                return end.trim().is_empty().then(|| format!("! {}", input.trim()));
            }
            _ => return None,
        };
        let (value, tail) = body.split_once(&format!("</{tag}>"))?;
        if slot.replace(value.trim()).is_some() {
            return None;
        }
        rest = tail.trim_start();
    }
    let name = name.filter(|name| !name.is_empty())?;
    Some(match args {
        Some(args) if !args.is_empty() => format!("{name} {args}"),
        _ => name.to_owned(),
    })
}
