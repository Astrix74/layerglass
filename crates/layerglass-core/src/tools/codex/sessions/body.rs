//! Expands Codex commands, diffs, MCP results and web actions.

use super::super::command::full;
use super::content::{Changed, Item, output_text};
use crate::model::PartKind;
use crate::redact::MASK;
use crate::sessions::{Part, Step};
use crate::sources::text::sensitive;
use serde_json::Value;

/// The content shown when a step expands.
pub(super) fn parts(_step: &Step, item: &Item) -> Vec<Part> {
    let text = |kind, text: Option<String>| Part::text(kind, text.unwrap_or_default());
    let pretty = |value: &Option<Value>| {
        let value = value.as_ref().filter(|v| !v.is_null())?;
        serde_json::to_string_pretty(value).ok()
    };
    match item {
        Item::CommandExecution {
            command,
            parsed_cmd,
            aggregated_output,
            ..
        } => {
            // Multiple reads share one output, so we can't isolate the portion that belongs to
            // public files.
            let output = aggregated_output.as_deref().and_then(|value| {
                let private = parsed_cmd
                    .iter()
                    .filter_map(|part| part.path.as_deref())
                    .any(sensitive);
                Part::text(
                    PartKind::Output,
                    if private && !value.is_empty() {
                        MASK
                    } else {
                        value
                    },
                )
            });
            [Part::text(PartKind::Command, full(command)), output]
                .into_iter()
                .flatten()
                .collect()
        }
        Item::FileChange {
            changes,
            stdout,
            stderr,
            ..
        } => {
            let mut out: Vec<_> = changes.iter().map(|(path, c)| diff(path, c)).collect();
            out.extend(text(PartKind::Output, stdout.clone()));
            out.extend(text(PartKind::Output, stderr.clone()));
            out
        }
        Item::McpToolCall {
            arguments,
            result,
            error,
            ..
        } => [
            text(PartKind::Input, pretty(arguments)),
            text(PartKind::Output, result.as_ref().map(mcp_text)),
            text(PartKind::Output, pretty(error)),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Item::DynamicToolCall {
            arguments,
            content_items,
            error,
            ..
        } => [
            text(PartKind::Input, pretty(arguments)),
            text(PartKind::Output, content_items.as_ref().map(output_text)),
            text(PartKind::Output, error.clone()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Item::FunctionCallOutput { output, .. } => {
            text(PartKind::Output, Some(output_text(output)))
                .into_iter()
                .collect()
        }
        Item::WebSearch { results, .. } | Item::Extension { results, .. } => {
            text(PartKind::Output, pretty(results))
                .into_iter()
                .collect()
        }
        _ => Part::text(PartKind::Prose, item.words())
            .into_iter()
            .collect(),
    }
}

/// Changes to one file. Records for added and deleted files contain the full text, so each line
/// gets a diff marker.
fn diff(path: &str, change: &Changed) -> Part {
    let sign = if change.kind == "delete" { '-' } else { '+' };
    let text = change.unified_diff.clone().unwrap_or_else(|| {
        let text = change.content.as_deref().unwrap_or_default();
        text.lines().map(|line| format!("{sign}{line}\n")).collect()
    });
    let target = change.move_path.as_deref().unwrap_or(path);
    Part::of_file(PartKind::Diff, path, target, text)
}

/// Extracts text from an MCP result. If no text is available, shows the JSON inside `Ok` or the
/// entire result if there is no `Ok` field.
fn mcp_text(result: &Value) -> String {
    let inner = result.get("Ok").unwrap_or(result);
    let texts: Vec<_> = inner
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| part.get("text")?.as_str())
        .collect();
    if texts.is_empty() {
        serde_json::to_string_pretty(inner).unwrap_or_default()
    } else {
        texts.join("\n")
    }
}
