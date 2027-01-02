//! Numbers only the user's own messages. The response checker receives both the material sent to
//! the tool and the quotes it may cite. The model sees neither operation output nor reasoning.

mod dialogue;
mod known;

pub(crate) use dialogue::{dialogue, dialogue_schema};
use std::collections::HashSet;

use layerglass_core::agents::MARKER;
use layerglass_core::model::{PartKind, StepKind};
use layerglass_core::{Session, mask};
use serde_json::json;

use crate::model::{PlannedFile, Quote, Reach, ReviewWindow, Suggestion, SuggestionStatus};
use crate::store::Book;
use crate::{Request, ReviewError};

pub(crate) const SCHEMA: &str = include_str!("../../prompts/schema.json");
const REVIEW: &str = include_str!("../../prompts/review.md");
const CHANGE: &str = include_str!("../../prompts/change.md");
const LIMIT: usize = 200_000;
const LONG: usize = 4_000;
const MESSAGE_HEAD: usize = 2_000;
const MESSAGE_TAIL: usize = 1_000;
const CONTEXT_HEAD: usize = 200;
const CONTEXT_TAIL: usize = 600;

/// Numbers sources starting at one in the order sent to the tool. The tool cannot cite omitted
/// material.
pub(crate) struct Material {
    pub text: String,
    pub quotes: Vec<Quote>,
    pub existing: HashSet<String>,
}

impl Material {
    /// Puts the marker on the first line so the session list can recognize Layerglass's own
    /// sessions even if the task is canceled.
    pub fn prompt(&self) -> String {
        format!("{MARKER}\n{REVIEW}\n{}\n{SCHEMA}", self.text)
    }
}

/// On acceptance, sends only the change the user chose. The tool returns a plain explanation
/// without having to follow the review schema.
pub(crate) fn change(suggestion: &Suggestion, reach: Reach, files: &[PlannedFile]) -> String {
    let plan = json!({"title":suggestion.title,"cause":suggestion.cause,"why":suggestion.why,
        "unverified":suggestion.unverified,"reach":reach,"files":files});
    format!("{MARKER}\n{CHANGE}\n{plan}")
}

/// Keeps both ends of long inputs to preserve requests that follow logs and conclusions at the end
/// of replies.
fn shorten(text: &str, head: usize, tail: usize, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let first = text.chars().take(head).collect::<String>();
    let last = text.chars().skip(count - tail).collect::<String>();
    let omitted = count - head - tail;
    format!("{first}… ({omitted} characters omitted) …{last}")
}

/// For text over 4,000 characters, keeps the first 2,000 and the last 1,000.
fn excerpt(text: &str) -> String {
    shorten(text, MESSAGE_HEAD, MESSAGE_TAIL, LONG)
}

/// Includes only brief context from the previous step and reply.
fn brief(text: &str) -> String {
    shorten(
        text,
        CONTEXT_HEAD,
        CONTEXT_TAIL,
        CONTEXT_HEAD + CONTEXT_TAIL,
    )
}

/// Takes only the last reply and operation titles from the preceding turn. Keeps only command names
/// because arguments can contain entire source files.
fn context(session: &Session, turn: u32) -> Result<String, ReviewError> {
    let Some(previous) = turn.checked_sub(1) else {
        return Ok(String::new());
    };
    let steps = session.review_steps(previous);
    let operations = steps
        .iter()
        .filter(|step| step.kind.is_operation())
        .map(|s| {
            let title = if s.kind == StepKind::Command {
                s.title.split_whitespace().next().unwrap_or_default()
            } else {
                &s.title
            };
            format!("{:?} {} ({:?})", s.kind, title, s.status)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut reply = String::new();
    if let Some(step) = steps.iter().rev().find(|s| s.kind == StepKind::Reply) {
        reply = session
            .parts(step.number, true)
            .map_err(|_| ReviewError::Unknown)?
            .into_iter()
            .filter(|part| part.kind == PartKind::Prose)
            .map(|part| part.text)
            .collect::<Vec<_>>()
            .join("\n");
        if reply.is_empty() {
            reply = step.title.clone();
        }
    }
    Ok(format!(
        "Previous operations: {}\nLast reply: {}\n",
        continued(&brief(&operations)),
        continued(&brief(&reply))
    ))
}

/// Indent multiline pastes so a number at the start of a line cannot look like a new message. Apply
/// indentation only to the outgoing text and preserve the original wording in quotes.
fn continued(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace(['\n', '\r', '\u{2028}', '\u{2029}'], "\n    ")
}

/// Includes only enough text from existing suggestions to recognize the same issue. Leaves out
/// previously saved quotes to avoid sending them again.
fn background(
    request: &Request,
    book: &Book,
    projects_by_id: &[&String],
    budget: usize,
) -> (String, HashSet<String>) {
    let mut ids = HashSet::new();
    let mut text = String::new();
    let mut left = budget.saturating_sub(known::HEADINGS);
    let mut add = |line: String| {
        let len = line.chars().count();
        if len > left {
            return false;
        }
        left -= len;
        text.push_str(&line);
        true
    };
    add(format!(
        "Configuration folder: {}\n",
        mask(&request.agent.home.to_string_lossy())
    ));
    if !request.agent.places.is_empty() {
        add(format!(
            "Personal files outside that folder: {}\n",
            request.agent.places.join(", ")
        ));
    }
    if request.place.project.is_none() {
        add("Projects:\n".into());
        for (index, &id) in projects_by_id.iter().enumerate() {
            let path = &request.folders[id];
            let name = request
                .sessions
                .iter()
                .filter_map(|(s, _)| s.project.as_ref())
                .find(|p| &p.id == id)
                .map(|p| mask(&p.name))
                .unwrap_or_else(|| mask(&path.file_name().unwrap_or_default().to_string_lossy()));
            let project =
                json!({"number":index+1,"name":name,"folder":mask(&path.to_string_lossy())});
            add(format!("{project}\n"));
        }
    }
    add("Existing suggestions:\n".into());
    let projects: HashSet<_> = request
        .sessions
        .iter()
        .filter_map(|(row, _)| Some(row.project.as_ref()?.id.as_str()))
        .collect();
    let mut entries: Vec<_> = book
        .entries
        .values()
        .filter(|e| {
            e.suggestion.tool == request.place.tool
                && e.suggestion.setup == request.place.setup
                && e.revised_project().is_none_or(|id| projects.contains(id))
        })
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.suggestion.updated));
    for entry in entries {
        let s = &entry.suggestion;
        let status = match s.status {
            SuggestionStatus::Open if !entry.visible => "seen once",
            SuggestionStatus::Open => "open",
            SuggestionStatus::Rejected => "rejected",
            SuggestionStatus::Changed { .. } => "changed",
            SuggestionStatus::Changing { .. } => "changing",
            SuggestionStatus::Failed { .. } => "failed",
        };
        let mut row = json!({"id":s.id,"status":status,"title":mask(&s.title),"cause":s.cause,"why":excerpt(&mask(&s.why)),
            "count":s.quotes.len(),"project":s.project.as_ref().map(|p|mask(&p.name))});
        if entry.revised {
            row["scope"] = json!(s.reach);
        }
        let merged = !book.entries.contains_key(&entry.first);
        if merged {
            row["first_id"] = json!(entry.first);
        }
        if add(format!("{row}\n")) {
            if merged {
                ids.insert(entry.first.clone());
            }
            ids.insert(s.id.clone());
        }
    }
    // Include project numbers in the scope because rules in different projects often share a name.
    let scope = |projects: &[String]| {
        if projects.is_empty() {
            return "global".into();
        }
        let numbers = projects.iter().map(|id| {
            projects_by_id
                .binary_search(&id)
                .map_or("project".into(), |i| format!("project #{}", i + 1))
        });
        numbers.collect::<Vec<_>>().join(", ")
    };
    let helpers = known::helpers(&request.known, scope, left);
    left = left.saturating_sub(helpers.chars().count());
    let rules = known::rules(&request.known, scope, left, true);
    (text + &helpers + &rules, ids)
}

/// Sends only user messages from the specified interval. Selects as many of the most recent
/// messages as fit, then numbers them from oldest to newest.
pub(crate) fn prepare(
    request: &Request,
    book: &Book,
    window: Option<ReviewWindow>,
) -> Result<Material, ReviewError> {
    let mut turns = Vec::new();
    for (index, (_, session)) in request.sessions.iter().enumerate() {
        for (number, time, _) in session.review_inputs() {
            if window.is_none_or(|interval| interval.contains(time)) {
                turns.push((time, index, number));
            }
        }
    }
    turns.sort_by_key(|&(time, index, number)| (time, std::cmp::Reverse(index), number));
    let mut projects: Vec<_> = request.folders.keys().collect();
    projects.sort_unstable();
    let (background, existing) = background(request, book, &projects, LIMIT / 2);
    let total = turns.len();
    let mut left = LIMIT
        - background.chars().count()
        - "Conversations:\n18446744073709551615 messages omitted.\n".len();
    let mut chosen = Vec::new();
    for (time, index, turn) in turns.into_iter().rev() {
        let (row, session) = &request.sessions[index];
        let text = session.words(turn).map_err(|_| ReviewError::Unknown)?;
        if text.trim().is_empty() {
            continue;
        }
        let project = row
            .project
            .as_ref()
            .map(|p| {
                let number = projects
                    .binary_search(&&p.id)
                    .map_or(String::new(), |i| format!(" #{}", i + 1));
                format!("{number}: {}", continued(&excerpt(&p.name)))
            })
            .unwrap_or_else(|| ": unknown".to_string());
        let source = format!(
            "Session #{}: {} | Project{project}\n{}",
            index + 1,
            continued(&excerpt(&row.title)),
            context(session, turn)?
        );
        let text = excerpt(&text);
        let size =
            source.chars().count() + continued(&text).chars().count() + total.to_string().len() + 4;
        if size > left {
            break;
        }
        left -= size;
        chosen.push((
            source,
            Quote {
                session: row.clone(),
                turn,
                time,
                text,
            },
        ));
    }
    if chosen.is_empty() {
        return Err(ReviewError::NothingToReview);
    }
    let mut text = format!("{background}Conversations:\n");
    if chosen.len() < total {
        text.push_str(&format!("{} messages omitted.\n", total - chosen.len()));
    }
    let mut quotes = Vec::new();
    for (source, quote) in chosen.into_iter().rev() {
        text.push_str(&format!(
            "{source}[{}] {}\n",
            quotes.len() + 1,
            continued(&quote.text)
        ));
        quotes.push(quote);
    }
    Ok(Material {
        text,
        quotes,
        existing,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/material.rs"]
mod tests;
