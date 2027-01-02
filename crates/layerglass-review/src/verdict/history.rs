//! Uses the first suggestion for an issue to find pending items, the last change time, and
//! previously rejected evidence.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use layerglass_core::mask;

use super::Proposal;
use crate::material::Material;
use crate::model::{Quote, Reach, Suggestion, SuggestionStatus};
use crate::store::{Book, Entry};
use crate::{Request, ReviewError};

/// Titles and project names can change. A rewritten quote at the same position counts as new
/// evidence.
pub(super) fn identity(quote: &Quote) -> (&str, u32, &str) {
    (&quote.session.id, quote.turn, &quote.text)
}

/// The most recent time a change addressed the same issue globally and in each project.
#[derive(Default)]
pub(crate) struct Changes<'a> {
    global: Option<i64>,
    projects: HashMap<&'a str, i64>,
}

impl<'a> Changes<'a> {
    /// Records only the scope the user actually selected.
    pub(crate) fn record(&mut self, suggestion: &'a Suggestion) {
        match suggestion.reach {
            Reach::Global => self.global = self.global.max(Some(suggestion.updated)),
            Reach::Project => {
                if let Some(project) = &suggestion.project {
                    self.projects
                        .entry(&project.id)
                        .and_modify(|t| *t = (*t).max(suggestion.updated))
                        .or_insert(suggestion.updated);
                }
            }
        }
    }

    /// Only global changes and changes in the quote's own project affect it.
    pub(super) fn latest(&self, quote: &Quote) -> Option<i64> {
        let project = quote.session.project.as_ref();
        self.global
            .max(project.and_then(|p| self.projects.get(p.id.as_str()).copied()))
    }

    /// A quote affected by earlier changes must have a timestamp later than the most recent
    /// applicable change.
    pub(crate) fn accepts(&self, quote: &Quote) -> bool {
        self.latest(quote)
            .is_none_or(|last| quote.time.is_some_and(|time| time > last))
    }
}

/// Combines history only for the same tool, setup, and initial suggestion.
#[derive(Default)]
pub(super) struct History<'a> {
    pub first: Option<&'a str>,
    pub current: Option<&'a Entry>,
    pub changes: Changes<'a>,
    rejected: HashSet<(&'a str, u32, &'a str)>,
}

impl<'a> History<'a> {
    /// Accepts a previous ID only if the tool received it. Without an ID, matches the trimmed,
    /// masked title and cause so duplicates in the same reply can merge.
    pub fn find(
        book: &'a Book,
        request: &Request,
        material: &Material,
        row: &Proposal,
    ) -> Option<Self> {
        let projects: HashSet<_> = row
            .evidence
            .iter()
            .filter_map(|number| number.as_u64()?.checked_sub(1))
            .filter_map(|index| material.quotes.get(index as usize))
            .filter_map(|q| Some(q.session.project.as_ref()?.id.as_str()))
            .collect();
        let in_scope = |entry: &Entry| {
            let s = &entry.suggestion;
            s.tool == request.place.tool
                && s.setup == request.place.setup
                && entry
                    .revised_project()
                    .is_none_or(|id| projects.contains(id))
        };
        let first = if let Some(id) = &row.same_as {
            if !material.existing.contains(id) {
                return None;
            }
            // The first suggestion may have been reopened and merged into a recurrence. Its ID
            // still appears in the material for this series of suggestions.
            let source = book.entries.get(id).or_else(|| {
                book.entries
                    .values()
                    .find(|e| in_scope(e) && &e.first == id)
            })?;
            if !in_scope(source) {
                return None;
            }
            &source.first
        } else {
            let title = mask(row.title.trim());
            let found = book
                .entries
                .values()
                .filter(|e| {
                    in_scope(e) && e.suggestion.cause == row.cause && e.suggestion.title == title
                })
                .max_by_key(|e| {
                    (
                        e.revised_project().is_some()
                            && e.suggestion.status == SuggestionStatus::Open,
                        e.suggestion.updated,
                        matches!(e.suggestion.status, SuggestionStatus::Open),
                    )
                });
            let Some(source) = found else {
                return Some(Self::default());
            };
            &source.first
        };
        let mut history = Self {
            first: Some(first),
            ..Self::default()
        };
        for entry in book
            .entries
            .values()
            .filter(|e| &e.first == first && in_scope(e))
        {
            let s = &entry.suggestion;
            match s.status {
                SuggestionStatus::Rejected => {
                    history.rejected.extend(s.quotes.iter().map(identity))
                }
                SuggestionStatus::Changed { .. } => history.changes.record(s),
                SuggestionStatus::Changing { .. } => return None,
                SuggestionStatus::Open | SuggestionStatus::Failed { .. } => {
                    let priority = |e: &Entry| {
                        (
                            matches!(e.suggestion.status, SuggestionStatus::Open),
                            e.suggestion.updated,
                        )
                    };
                    if history
                        .current
                        .is_none_or(|old| priority(entry) > priority(old))
                    {
                        history.current = Some(entry);
                    }
                }
            }
        }
        Some(history)
    }

    /// For a recurring issue, keeps only messages after the last change. Excludes all evidence
    /// previously rejected for this issue.
    pub fn accepts(&self, quote: &Quote) -> bool {
        self.current
            .and_then(Entry::revised_project)
            .is_none_or(|id| quote.session.project.as_ref().is_some_and(|p| p.id == id))
            && self.changes.accepts(quote)
            && !self.rejected.contains(&identity(quote))
    }
}

impl Book {
    /// Reopening or undoing can merge into a compatible pending suggestion, even one hidden after a
    /// single quote. Active discussions, ongoing changes, and change results stay separate.
    pub(crate) fn reopen(&mut self, id: &str, now: i64) -> Result<String, ReviewError> {
        let mut old = self.entries.remove(id).ok_or(ReviewError::Unknown)?;
        let original = &old.suggestion;
        let evidence_roots = old.evidence_folders();
        let pending = self.entries.values_mut().find(|entry| {
            let s = &entry.suggestion;
            entry.first == old.first
                && s.tool == original.tool
                && s.setup == original.setup
                && old.revised_project() == entry.revised_project()
                && s.status == SuggestionStatus::Open
                && !s.talking()
                && (original.allows_global() || !s.allows_global())
                && {
                    let current = entry.evidence_folders();
                    evidence_roots
                        .iter()
                        .all(|(id, folder)| current.get(id).is_none_or(|other| other == folder))
                }
        });
        let Some(pending) = pending else {
            let s = &mut Arc::make_mut(&mut old).suggestion;
            s.status = SuggestionStatus::Open;
            s.rejected_reach = None;
            s.updated = now;
            self.entries.insert(id.to_owned(), old);
            return Ok(id.to_owned());
        };
        let entry = Arc::make_mut(pending);
        entry.visible = true;
        entry.evidence_roots.extend(evidence_roots);
        let s = &mut entry.suggestion;
        s.prepend_history(original);
        let mut seen: HashSet<_> = s.quotes.iter().map(identity).collect();
        let additional: Vec<_> = original
            .quotes
            .iter()
            .filter(|q| seen.insert(identity(q)))
            .cloned()
            .collect();
        s.quotes.extend(additional);
        s.quotes
            .sort_by_key(|q| std::cmp::Reverse((q.time, q.turn)));
        s.updated = now;
        for run in self
            .runs
            .values_mut()
            .filter(|r| r.suggestions.iter().any(|old| old == id))
        {
            let run = Arc::make_mut(run);
            run.added.retain(|old| old != id);
            run.updated.retain(|old| old != id);
            let ids = &mut run.suggestions;
            ids.retain(|old| old != id);
            if !ids.contains(&s.id) {
                ids.push(s.id.clone());
            }
        }
        Ok(s.id.clone())
    }
}
