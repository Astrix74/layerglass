//! Reads structured message bodies and usage and reconstructs diffs from the edit fragments
//! recorded by the tool.

use super::{Index, Part, Span, Step, excerpt, index::Change};
use crate::model::{PartKind, StepKind, TokenUse};
use serde_json::Value;

/// Reads a JSON string field without inventing content if it's missing.
pub(crate) fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A message can be plain text or a series of text and attachment blocks. Attachments stay out of
/// the text.
pub(crate) fn text(value: &Value) -> String {
    match value.as_array() {
        Some(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        None => string(value).to_owned(),
    }
}

/// A single line can contain multiple reasoning blocks, replies, and session changes.
pub(crate) fn prose(
    index: &mut Index,
    kind: StepKind,
    body: &str,
    time: Option<i64>,
    at: Span,
    block: usize,
) {
    index.step(text_step(kind, body, time, at, block));
}

/// Builds a text step so the caller can set its result or duration before indexing.
pub(crate) fn text_step(
    kind: StepKind,
    body: &str,
    time: Option<i64>,
    at: Span,
    block: usize,
) -> Step {
    let mut step = Step::new(kind, body, time, at);
    step.block = block;
    step.has_content = !body.is_empty();
    step
}

/// Usage for one reply. Each tool accounts for cache hits within input and reasoning within output
/// according to its own rules.
pub(crate) fn tokens(
    index: &mut Index,
    input: u64,
    cached: u64,
    output: u64,
    thinking: Option<u64>,
) {
    let current = TokenUse {
        input,
        cached,
        output,
        thinking,
    };
    index.ensure_turn(index.last);
    index.charge(index.turns.len() - 1, TokenUse::default(), current);
    index.context(current.size(), None);
    if let Some(name) = index.model.as_deref() {
        let name = crate::redact::mask(name);
        if let Some(model) = index.info.models.iter_mut().find(|m| m.name == name) {
            model
                .tokens
                .get_or_insert_default()
                .replace(TokenUse::default(), current);
        }
    }
}

/// If a successful edit records only the replacement fragments, shows those fragments without
/// reading the file from disk.
pub(crate) fn replacement(path: &str, old: &str, new: &str) -> Part {
    let mut text = String::new();
    for (prefix, s) in [('-', old), ('+', new)] {
        for line in s.lines() {
            text.push(prefix);
            text.push_str(line);
            text.push('\n');
        }
    }
    Part::of_file(PartKind::Diff, path, path, text)
}

/// Only steps that successfully write a file count toward the file list.
pub(crate) fn change(diff: &Part) -> Option<Change> {
    let path = diff.file.as_ref().filter(|path| !path.is_empty())?;
    let (added, removed) = excerpt::changed_lines(diff.text.lines());
    Some(Change {
        path: path.clone(),
        added,
        removed,
        ..Default::default()
    })
}

/// Milliseconds between a tool call and its result.
pub(crate) fn elapsed(start: Option<i64>, end: Option<i64>) -> Option<u64> {
    u64::try_from(end?.checked_sub(start?)?).ok()
}
