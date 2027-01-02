//! Tools record much more than user input as user messages. Each tool's reader handles its own
//! markers. This module recognizes only patterns common to several tools.

use super::envelope;
use crate::model::Speaker;

/// Orca forwards mail from other agents in user messages. This header appears on the first line.
const AGENT_MAIL: &str = "──── From: ";

/// The trailing instructions and IDs are for the agent and fall outside the message body.
const MAIL_NOTES: &[&str] = &[
    "[Agent mail.",
    "[Reply: orca ",
    "[Payload: {",
    "[To give this worker more work: orca ",
];

/// The first sentence Orca places in a user message when assigning a task. Command instructions for
/// the agent follow, with the task itself after `BRIEF_TASK`.
const BRIEF: &str = "You are working inside Orca, a multi-agent IDE. You are a dispatched worker.";
const BRIEF_TASK: &str = "\n=== TASK ===\n";

/// Fixed messages the program automatically sends to resume an interrupted session.
const RESUMED: &[&str] = &["Continue where you left off.", "Tool loaded."];

/// Tags that only the program adds at the start of session messages.
const PROGRAM_TAGS: &[&str] = &[
    "task-notification",
    "system-reminder",
    "environment_context",
    "user_instructions",
    "subagent_notification",
    "turn_aborted",
];

/// Uses the text to identify messages from other sources and the user's answers to questions.
/// Returns `None` for unrecognized text so the caller can use the tool's markers.
pub(crate) fn of(text: &str) -> Option<Speaker> {
    let text = text.trim_start();
    if text.starts_with(envelope::ANSWER) {
        return Some(Speaker::Answer);
    }
    if text.starts_with(AGENT_MAIL) || text.starts_with(BRIEF) {
        return Some(Speaker::Agent);
    }
    let resumed = RESUMED.iter().any(|sentence| {
        text.strip_prefix(sentence)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" Retry with "))
    });
    let tagged = text
        .strip_prefix('<')
        .and_then(|rest| rest.split(['>', ' ', '\n']).next())
        .is_some_and(|tag| PROGRAM_TAGS.contains(&tag));
    (resumed || tagged).then_some(Speaker::Automatic)
}

/// Extracts the task Orca assigned without the preceding command instructions. Returns `None` for
/// messages that aren't task briefs.
pub(super) fn task(text: &str) -> Option<&str> {
    let (_, task) = text
        .trim_start()
        .strip_prefix(BRIEF)?
        .split_once(BRIEF_TASK)?;
    Some(task.trim()).filter(|task| !task.is_empty())
}

/// Extracts text written by another agent. Strips command instructions from task briefs and
/// trailing reply instructions from mail.
pub(super) fn written(text: &str) -> &str {
    if let Some(task) = task(text) {
        return task;
    }
    let text = text.trim();
    if !text.starts_with(AGENT_MAIL) {
        return text;
    }
    let mut end = text.len();
    for line in text.split_inclusive('\n').rev() {
        let shown = line.trim();
        let note = MAIL_NOTES.iter().any(|note| shown.starts_with(note));
        if !note && !shown.is_empty() && !shown.chars().all(|c| c == '─') {
            break;
        }
        end -= line.len();
    }
    text[..end].trim_end()
}

/// Returns the text inside the tag named `name`, or `None` if the tag is absent.
pub(crate) fn tagged<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{name}>"))? + name.len() + 2;
    let end = start + text[start..].find(&format!("</{name}>"))?;
    Some(text[start..end].trim())
}

#[cfg(test)]
#[path = "../../tests/unit/sessions/speaker.rs"]
mod tests;
