//! Checks the evidence, scope, and write destinations for each suggestion in the tool's reply. Only
//! IDs that appeared in the material can be cited.

mod dialogue;
mod history;

pub(crate) use dialogue::{DialogueAnswer, dialogue};
pub(crate) use history::Changes;
use history::{History, identity};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use layerglass_core::{Roots, local_path, mask};
use serde::Deserialize;
use serde_json::{Deserializer, Value};

use crate::Request;
use crate::change::{Allowed, planned};
use crate::material::Material;
use crate::model::{Cause, PlannedFile, Quote, Reach, ReviewProject, Suggestion, SuggestionStatus};
use crate::store::{Book, Entry};

/// Reads the outer container first so one malformed suggestion doesn't affect the others.
#[derive(Deserialize)]
struct Response {
    suggestions: Vec<Value>,
}

/// The tool's proposal is unverified and can't be saved directly as a suggestion.
#[derive(Deserialize)]
pub(crate) struct Proposal {
    title: String,
    cause: Cause,
    why: String,
    unverified: Option<String>,
    evidence: Vec<Value>,
    same_as: Option<String>,
    reach: Reach,
    project_files: Vec<Value>,
    global_files: Vec<Value>,
}

/// Allows introductory text, code fences, and closing remarks. The JSON parser handles braces and
/// escapes inside strings.
fn response(text: &str) -> Option<Vec<Value>> {
    for (start, _) in text.match_indices('{') {
        let mut reader = Deserializer::from_str(&text[start..]);
        if let Ok(answer) = Response::deserialize(&mut reader) {
            return Some(answer.suggestions);
        }
    }
    None
}

/// Keeps each well-formed proposal. An empty list is valid, but a nonempty list with no valid
/// proposals fails the review.
pub(crate) fn parse(text: &str) -> Option<Vec<Proposal>> {
    let rows = response(text)?;
    let empty = rows.is_empty();
    let valid: Vec<_> = rows
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    (empty || !valid.is_empty()).then_some(valid)
}

/// Checks file locations and removes duplicate targets and files without a description of the
/// proposed change.
fn files(
    roots: &Roots,
    folder: Option<&Path>,
    reach: Reach,
    items: Vec<Value>,
    allowed: Allowed<'_>,
) -> Vec<PlannedFile> {
    let mut paths = HashSet::new();
    items
        .into_iter()
        .filter_map(|item| {
            let mut file: PlannedFile = serde_json::from_value(item).ok()?;
            let path = planned(roots, folder?, reach, &file.path, allowed)?;
            file.change = mask(file.change.trim());
            (!file.change.is_empty() && paths.insert(local_path(&path).ok()?)).then_some(file)
        })
        .collect()
}

/// For a new issue, selects the project with the most quotes. The earliest message breaks ties. The
/// order of evidence IDs doesn't affect the result.
fn majority(quotes: &[Quote]) -> Option<&ReviewProject> {
    let mut counts = HashMap::new();
    for project in quotes.iter().filter_map(|q| q.session.project.as_ref()) {
        *counts.entry(&project.id).or_insert(0usize) += 1;
    }
    quotes
        .iter()
        .filter_map(|quote| {
            let project = quote.session.project.as_ref()?;
            let order = (
                std::cmp::Reverse(counts[&project.id]),
                quote.time.unwrap_or(i64::MAX),
                &quote.session.id,
                quote.turn,
            );
            Some((order, project))
        })
        .min_by_key(|(order, _)| *order)
        .map(|(_, project)| project)
}

/// A reply and the evidence the tool actually saw.
pub(crate) struct Verdict<'a> {
    pub request: &'a Request,
    pub roots: &'a Roots,
    pub material: &'a Material,
    pub now: i64,
    pub run: &'a str,
    pub pending: &'a HashSet<String>,
}

impl Verdict<'_> {
    /// Reads the latest decisions at commit time so the state at the start of the review can't
    /// overwrite a choice the user just made.
    pub fn apply(&self, book: &mut Book, rows: Vec<Proposal>) -> Vec<String> {
        let mut ids = Vec::new();
        for (index, row) in rows.into_iter().enumerate() {
            let Some(history) = History::find(book, self.request, self.material, &row) else {
                continue;
            };
            if let Some(entry) = self.check(row, history, index) {
                let id = entry.suggestion.id.clone();
                if !ids.contains(&id) {
                    ids.push(id.clone());
                }
                book.entries.insert(id, Arc::new(entry));
            }
        }
        ids
    }

    /// Keeps the parts that can be verified. Rejected evidence can't prompt the same suggestion
    /// again. A previously addressed issue gets a new suggestion with the time of the last change.
    fn check(&self, row: Proposal, history: History<'_>, index: usize) -> Option<Entry> {
        let request = self.request;
        let title = mask(row.title.trim());
        let why = mask(row.why.trim());
        if title.is_empty() || why.is_empty() {
            return None;
        }
        let mut id = format!("{}-{index}", self.run);
        let mut seen = HashSet::new();
        let mut quotes = Vec::new();
        for number in row.evidence.iter().filter_map(Value::as_u64) {
            if let Some(quote) = number
                .checked_sub(1)
                .and_then(|n| self.material.quotes.get(n as usize))
                && history.accepts(quote)
                && seen.insert(identity(quote))
            {
                quotes.push(quote.clone());
            }
        }
        if quotes.is_empty() {
            return None;
        }
        let existing = history.current;
        let mut evidence_roots = existing.map(Entry::evidence_folders).unwrap_or_default();
        let projects: HashSet<_> = quotes
            .iter()
            .filter_map(|q| Some(q.session.project.as_ref()?.id.as_str()))
            .collect();
        for id in projects {
            if let Some(path) = request.folders.get(id).and_then(|f| local_path(f).ok()) {
                // If a link changes targets, don't attach messages from the new directory to the
                // old project or overwrite its previous resolved location.
                if evidence_roots.get(id).is_some_and(|old| old != &path) {
                    return None;
                }
                evidence_roots.insert(id.to_owned(), path);
            }
        }
        let source = majority(&quotes);
        let project = existing
            .and_then(|entry| entry.suggestion.project.as_ref())
            .or(source)
            .cloned();
        let same_project = project.as_ref().map(|p| &p.id) == source.map(|p| &p.id);
        let folder = source.and_then(|p| request.folders.get(&p.id));
        let mut project_files = files(
            self.roots,
            folder.map(|p| p.as_path()),
            Reach::Project,
            row.project_files,
            Allowed {
                own: source
                    .and_then(|p| request.own_files.get(&p.id))
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                places: &[],
            },
        );
        let mut global_files = files(
            self.roots,
            Some(&request.agent.home),
            Reach::Global,
            row.global_files,
            Allowed {
                own: &[],
                places: &request.agent.places,
            },
        );
        if project_files.is_empty() && global_files.is_empty() {
            return None;
        }
        let mut project_path = folder.and_then(|f| local_path(f).ok());
        let mut changed_before = quotes
            .iter()
            .filter_map(|q| history.changes.latest(q))
            .max();
        let mut visible = !request.automatic;
        if let Some(entry) = existing {
            let old = &entry.suggestion;
            id = old.id.clone();
            visible |= entry.visible;
            changed_before = old.changed_before.max(changed_before);
            let previous: HashSet<_> = old.quotes.iter().map(identity).collect();
            quotes.retain(|quote| !previous.contains(&identity(quote)));
            let new_evidence = !quotes.is_empty();
            quotes.extend(old.quotes.iter().cloned());
            let pending = old.talking() || self.pending.contains(&old.id);
            let failed = matches!(old.status, SuggestionStatus::Failed { .. });
            if entry.revised || pending || (failed && !new_evidence) {
                quotes.sort_by_key(|q| std::cmp::Reverse((q.time, q.turn)));
                let mut retained = entry.clone();
                retained.evidence_roots = evidence_roots;
                retained.suggestion.quotes = quotes;
                if failed && new_evidence && !pending {
                    retained.suggestion.status = SuggestionStatus::Open;
                    retained.suggestion.updated = self.now;
                }
                return Some(retained);
            }
            if old.project.is_some()
                && (!same_project || project_files.is_empty() || project_path != entry.project)
            {
                project_files = old.project_files.clone();
                project_path = entry.project.clone();
            }
            if !old.allows_global() {
                global_files.clear();
            }
            if global_files.is_empty() {
                global_files = old.global_files.clone();
            }
        }
        quotes.sort_by_key(|q| std::cmp::Reverse((q.time, q.turn)));
        if project_files.is_empty() && global_files.is_empty() {
            return None;
        }
        // The same issue appearing elsewhere doesn't mean the user wants to extend the change to
        // all projects.
        let recommended = if global_files.is_empty() {
            Reach::Project
        } else if project_files.is_empty() {
            Reach::Global
        } else {
            row.reach
        };
        visible |= quotes.len() >= 2;
        let mut entry = Entry {
            first: history.first.unwrap_or(&id).to_owned(),
            revised: false,
            evidence_roots,
            home: local_path(&request.agent.home).ok()?,
            project: project_path,
            visible,
            suggestion: Suggestion {
                turns: existing
                    .map(|e| e.suggestion.turns.clone())
                    .unwrap_or_default(),
                drafts: existing
                    .map(|e| e.suggestion.drafts.clone())
                    .unwrap_or_default(),
                revision: existing.map_or(0, |entry| entry.suggestion.revision),
                id,
                title,
                why,
                cause: row.cause,
                tool: request.place.tool,
                setup: request.place.setup.clone(),
                unverified: row
                    .unverified
                    .map(|v| mask(v.trim()))
                    .filter(|s| !s.is_empty()),
                project,
                project_files,
                global_files,
                quotes,
                changed_before,
                recommended,
                reach: recommended,
                rejected_reach: None,
                updated: self.now,
                status: SuggestionStatus::Open,
            },
        };
        if existing.is_none_or(|old| !entry.suggestion.same_draft(&old.suggestion)) {
            entry
                .suggestion
                .record_draft(crate::model::DraftAuthor::Review);
        }
        Some(entry)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/verdict.rs"]
mod tests;
