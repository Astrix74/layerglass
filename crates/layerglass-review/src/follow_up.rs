//! Tracks how many sessions have been reviewed since a suggestion was applied and whether the same
//! issue has recurred. Each query computes these results from review records and suggestions
//! without storing them separately.

use std::collections::{BTreeMap, HashSet};

use crate::coverage;
use crate::model::{FollowUp, FollowUpSuggestion, Reach, ReviewPlace, SuggestionStatus};
use crate::store::{Book, Entry};
use crate::verdict::Changes;

/// Groups sessions by project and keeps the timestamp of the latest message sent for review in each
/// session. Reviews with no identified project stay separate.
type Reviewed<'a> = BTreeMap<(Option<&'a str>, &'a str), i64>;

/// Counts only successful reviews. If a session has several reviews, use the latest message
/// timestamp across them.
fn reviewed<'a>(book: &'a Book, place: &ReviewPlace) -> Reviewed<'a> {
    let mut result = Reviewed::new();
    for history in coverage::succeeded(book, place) {
        for session in &history.run.sessions {
            let sent = history.coverage.get(&session.id);
            let Some(last) = sent.and_then(|c| c.last_sent) else {
                continue;
            };
            let project = session.project.as_ref().map(|p| p.id.as_str());
            result
                .entry((project, &session.id))
                .and_modify(|time| *time = (*time).max(last))
                .or_insert(last);
        }
    }
    result
}

/// For each applied suggestion, counts distinct sessions with reviewed messages written after the
/// change. For a project change, only messages from that project qualify.
pub(crate) fn all<'a>(
    book: &Book,
    place: &ReviewPlace,
    changed: impl Iterator<Item = &'a str>,
) -> Vec<FollowUp> {
    let mut sessions = None;
    changed
        .filter_map(|id| book.entries.get(id))
        .filter(|entry| matches!(entry.suggestion.status, SuggestionStatus::Changed { .. }))
        .map(|entry| {
            let sessions = sessions.get_or_insert_with(|| reviewed(book, place));
            one(book, entry, sessions)
        })
        .collect()
}

/// Recurring suggestions share the ID of the first suggestion. Include recurrences the user has yet
/// to see.
fn one(book: &Book, entry: &Entry, sessions: &Reviewed) -> FollowUp {
    let origin = &entry.suggestion;
    let since = origin.updated;
    let owner = origin.project.as_ref().map(|p| p.id.as_str());
    let applies = |project: Option<&str>| {
        origin.reach == Reach::Global || (owner.is_some() && project == owner)
    };
    let mut seen: HashSet<&str> = sessions
        .iter()
        .filter_map(|(&(project, id), &last)| (applies(project) && last > since).then_some(id))
        .collect();
    let mut quotes = Vec::new();
    let mut again = None;
    let related = book.entries.values().filter(|other| {
        let s = &other.suggestion;
        other.first == entry.first && s.tool == origin.tool && s.setup == origin.setup
    });
    let mut changes = Changes::default();
    for other in related.clone() {
        let s = &other.suggestion;
        if matches!(s.status, SuggestionStatus::Changed { .. }) {
            changes.record(s);
        }
    }
    for other in related.filter(|other| other.suggestion.id != origin.id) {
        let s = &other.suggestion;
        let before = quotes.len();
        quotes.extend(s.quotes.iter().filter(|q| {
            applies(q.session.project.as_ref().map(|p| p.id.as_str())) && changes.accepts(q)
        }));
        if quotes.len() > before && other.visible {
            again = again.max(Some((s.updated, &s.id)));
        }
    }
    seen.extend(quotes.iter().map(|q| q.session.id.as_str()));
    quotes.sort_by_key(|q| std::cmp::Reverse((q.time, q.turn)));
    FollowUp {
        suggestion: origin.id.clone(),
        sessions: seen.len() as u32,
        quotes: quotes.into_iter().cloned().collect(),
        again: again.map(|(_, id)| {
            let s = &book.entries[id].suggestion;
            FollowUpSuggestion {
                id: s.id.clone(),
                open: s.status == SuggestionStatus::Open,
                project: s.project.clone(),
            }
        }),
    }
}

#[cfg(test)]
#[path = "../tests/unit/follow_up.rs"]
mod tests;
