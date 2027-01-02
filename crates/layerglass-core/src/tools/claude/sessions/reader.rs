//! Reads Claude Code transcripts line by line to identify who spoke, what happened at each step,
//! and how it ended.

use std::borrow::Cow;

use crate::sessions::facts::json;

use super::content;
use super::operations::{assistant, result};
use super::records::{Attachment, Message, Row, Text, blocks, plain};
use super::usage::Replies;
use crate::model::{Speaker, StepKind};
use crate::redact::mask;
use crate::sessions::index::remember;
use crate::sessions::{Decoder, Index, Span, Step, excerpt, index::Change, speaker, time};

/// Records known to be irrelevant to the timeline include request caches, status, and statistics.
/// Their `type` comes first on the line, so the reader can skip them without parsing.
const SKIPPED: &[&str] = &[
    // Request caching, routing, and internal execution checkpoints.
    "api-request",
    "api-request-blob",
    "api-request-route",
    "api-request-shape",
    "atis-latch",
    "call-started",
    "data-flow-incomplete",
    "data-flow-records",
    "derived-from",
    "file-history-snapshot",
    "last-prompt",
    "mode",
    // Streaming progress, queues, session ownership, and titles and tool lists already present in
    // the content.
    "progress",
    "queue-operation",
    "session-owner",
    "summary",
    "tools-used",
];

/// Formats user messages for display. Reconstructs slash commands and `!` commands from tags as the
/// user entered them. Keeps only the summary of a background task notification.
pub(super) fn said(text: &str) -> Cow<'_, str> {
    if let Some(command) = content::command(text) {
        return command.into();
    }
    if text.starts_with("<task-notification>") {
        return speaker::tagged(text, "summary").unwrap_or(text).into();
    }
    text.into()
}

/// Uses the same permission decision to identify denials when indexing and expanding the user's
/// words.
pub(super) fn denied(row: &Row, text: &str) -> bool {
    row.permission_decision
        .as_ref()
        .is_some_and(|d| d.decision.as_deref() == Some("reject"))
        || text.starts_with("The user doesn't want to")
}

/// The reason the user gave for rejecting an operation, or `None` if the user gave none.
pub(super) fn refusal(result: &str) -> Option<String> {
    let (_, reason) = result.split_once("the user said:\n")?;
    let reason = reason.split("\n\nNote:").next()?.trim();
    (!reason.is_empty()).then(|| reason.to_owned())
}

/// These messages give the main session's ID and working directory. The project and session lists
/// use them to recognize transcripts.
pub(super) fn is_message(kind: &str) -> bool {
    matches!(kind, "user" | "assistant" | "attachment" | "system")
}

/// Reads transcripts line by line. Remembers which replies already count toward usage when reading
/// resumes.
#[derive(Default)]
pub(super) struct Reader {
    pub child: bool,
    pub(super) replies: Replies,
    pub(super) stops: super::hooks::Stops,
}

impl Decoder for Reader {
    /// Records steps, basic details, and costs by message type.
    fn line(&mut self, line: &str, at: Span, index: &mut Index) {
        if line
            .strip_prefix(r#"{"type":""#)
            .and_then(|rest| rest.split('"').next())
            .is_some_and(|kind| SKIPPED.contains(&kind))
        {
            return;
        }
        let Ok(row) = serde_json::from_str::<Row>(line) else {
            index.damaged += 1;
            return;
        };
        let when = row.timestamp.as_ref().and_then(|t| time::parse(&t.0));
        if row.is_sidechain && !self.child {
            return;
        }
        match row.kind.as_ref() {
            kind if is_message(kind) => {
                if index.info.native_id.is_empty()
                    && let Some(id) = if self.child {
                        &row.agent_id
                    } else {
                        &row.session_id
                    }
                {
                    index.info.native_id = id.0.to_string();
                }
                index.seen(when);
                about(&row, index);
            }
            "permission-mode" => return about(&row, index),
            "cost-state" => {
                if let Some(usd) = row.cost.filter(|usd| *usd >= 0.0) {
                    index.info.cost = Some((usd * 1_000_000.0).round() as u64);
                }
                return;
            }
            "custom-title" => return index.title = row.custom_title,
            "pr-link" => return super::events::linked(&json(line), index),
            kind if SKIPPED.contains(&kind) => return,
            kind => return index.unknown(kind),
        }
        match row.kind.as_ref() {
            "user" => self.user(&row, when, at, index),
            "assistant" => assistant(&row, when, at, index, &mut self.replies),
            "attachment" => self.attachment(&row, when, at, index),
            "system" => super::events::system(&row, line, when, at, index, &mut self.stops),
            _ => {}
        }
    }
}

/// Each message records the directory, version, and branch. Uses the first directory and the most
/// recent version and branch.
fn about(row: &Row, index: &mut Index) {
    if index.info.opened_from.is_none()
        && let Some(from) = row.entrypoint.as_ref().filter(|s| !s.0.is_empty())
    {
        index.info.opened_from = Some(mask(&from.0));
    }
    if let Some(mode) = &row.permission_mode {
        remember(&mut index.info.permissions, &mode.0);
    }
    if let (None, Some(cwd)) = (&index.folder, &row.cwd) {
        index.folder = Some(cwd.0.to_string());
    }
    for (slot, value) in [
        (&mut index.version, &row.version),
        (&mut index.branch, &row.git_branch),
    ] {
        if let Some(value) = value.as_ref().filter(|v| !v.0.is_empty())
            && slot.as_deref() != Some(&*value.0)
        {
            *slot = Some(value.0.to_string());
        }
    }
}

impl Reader {
    /// A user message can contain the user's words, tool results, or content added by the tool
    /// itself.
    fn user(&self, row: &Row, when: Option<i64>, at: Span, index: &mut Index) {
        let Some(content) = row
            .message
            .and_then(|m| serde_json::from_str::<Message>(m.get()).ok())
            .and_then(|m| m.content)
        else {
            return;
        };
        let results = blocks(content);
        let mut answered = false;
        for block in results.iter().filter(|b| b.kind.as_ref() == "tool_result") {
            answered = true;
            result(row, block, when, at, index);
        }
        if answered || row.is_meta {
            return;
        }
        let text = plain(content);
        if row.is_compact_summary {
            // Append the summary to the compaction step so it's visible when expanded.
            if let Some(step) = index
                .steps
                .iter_mut()
                .rev()
                .find(|s| s.kind == StepKind::Compaction)
            {
                step.result = Some(at);
                step.has_content = true;
            }
            return;
        }
        if text.starts_with("[Request interrupted by user") {
            index.step(Step::new(StepKind::Interruption, "", when, at));
            return;
        }
        if ["<local-command-", "<bash-stdout>", "<bash-stderr>"]
            .iter()
            .any(|tag| text.starts_with(tag))
        {
            return;
        }
        let program = row.prompt_source.as_ref().is_some_and(|s| s.0 == "system")
            || row
                .origin
                .as_ref()
                .is_some_and(|o| o.kind.as_deref().is_some_and(|kind| kind != "human"));
        let who = speaker::of(&text).unwrap_or(match (program, self.child) {
            (true, _) => Speaker::Automatic,
            // The parent agent writes the subagent's task.
            (false, true) => Speaker::Agent,
            (false, false) => Speaker::User,
        });
        index.turn(who, &said(&text), when, at);
    }

    /// Queued messages reach the agent while it's working, without a separate user message.
    /// Attachments also record loaded rules.
    fn attachment(&mut self, row: &Row, when: Option<i64>, at: Span, index: &mut Index) {
        let Some(found) = row
            .attachment
            .and_then(|a| serde_json::from_str::<Attachment>(a.get()).ok())
        else {
            return;
        };
        match found.kind.as_ref() {
            "queued_command" => {
                let typed = found.command_mode.is_some_and(|mode| mode.0 == "prompt");
                let (true, None, Some(prompt)) = (typed, &found.origin, found.prompt) else {
                    return;
                };
                let text = plain(prompt);
                let who = speaker::of(&text).unwrap_or(Speaker::Interjection);
                index.turn(who, &said(&text), when, at);
            }
            "deferred_tools_delta" => {
                if let Some(a) = row.attachment {
                    super::events::servers(&json(a.get()), index);
                }
            }
            kind if kind.starts_with("hook_") => {
                if let Some(a) = row.attachment {
                    let value = json(a.get());
                    if matches!(kind, "hook_system_message" | "hook_additional_context") {
                        super::hooks::message(&value, when, at, index);
                    } else {
                        super::hooks::record(&value, when, at, index, &mut self.stops);
                    }
                }
            }
            "instructions" => {
                for file in &found.files {
                    index.rule(&file.path, false, when, at);
                }
            }
            _ => {}
        }
    }
}

/// Computes changes to one file from unified diff lines.
pub(super) fn change(path: &str, lines: &[Text<'_>], created: bool, deleted: bool) -> Change {
    let (added, removed) = excerpt::changed_lines(lines.iter().map(AsRef::as_ref));
    Change {
        path: path.to_owned(),
        added,
        removed,
        created,
        deleted,
    }
}
