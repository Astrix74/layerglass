//! Editing, switching, and restoring drafts all use file paths from the database. None of these
//! operations starts the tool or changes the user's files.

use std::path::{Path, PathBuf};

use layerglass_core::{local_path, mask, project_id};

use super::{ReviewError, Reviews, now};
use crate::model::{DraftAuthor, DraftScope, Reach, Suggestion, SuggestionDraft, SuggestionStatus};
use crate::store::Entry;

/// The window returns only text, a scope, or a draft number. Text follows the original file order.
/// `None` removes an item. Replacement text must contain a non-whitespace character.
pub enum DraftAction {
    Edit {
        source: Reach,
        changes: Vec<Option<String>>,
    },
    Switch(DraftScope),
    Restore(u32),
}

impl Entry {
    /// Checks the actual directory against the one recorded for the project and requires a quote
    /// from that project. Without a recorded directory, the project ID must match the actual
    /// location.
    pub(super) fn check_project(&self, id: &str, folder: &Path) -> Result<PathBuf, ReviewError> {
        let folder = local_path(folder)?;
        layerglass_core::open_local_directory(&folder)?;
        let bound = self
            .evidence_folders()
            .get(id)
            .map_or_else(|| project_id(&folder) == id, |path| path == &folder);
        if !bound
            || folder.starts_with(&self.home)
            || !self
                .suggestion
                .quotes
                .iter()
                .any(|q| q.session.project.as_ref().is_some_and(|p| p.id == id))
        {
            return Err(ReviewError::Unknown);
        }
        Ok(folder)
    }

    /// Discussions and local edits share the same revision, status, and concurrency checks.
    pub(super) fn editable(&self, revision: u32) -> Result<(), ReviewError> {
        let s = &self.suggestion;
        if s.revision != revision {
            return Err(ReviewError::SuggestionChanged);
        }
        if s.talking() {
            return Err(ReviewError::Busy);
        }
        if !self.visible || s.status != SuggestionStatus::Open {
            return Err(ReviewError::Unknown);
        }
        Ok(())
    }

    /// Creates a new draft from the selected history entry without overwriting existing versions or
    /// evidence added later.
    fn update(
        &mut self,
        action: DraftAction,
        folder: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Result<Suggestion, ReviewError> {
        let s = &self.suggestion;
        let draft = match action {
            DraftAction::Edit { source, changes } => {
                let mut draft = s.drafts.last().cloned().ok_or(ReviewError::Unknown)?;
                draft.select(source)?;
                let files = match source {
                    Reach::Project => &mut draft.project_files,
                    Reach::Global => &mut draft.global_files,
                };
                if changes.len() != files.len() {
                    return Err(ReviewError::Unknown);
                }
                let mut kept = Vec::new();
                for (mut file, change) in files.drain(..).zip(changes) {
                    if let Some(change) = change {
                        if change.trim().is_empty() {
                            return Err(ReviewError::Unknown);
                        }
                        file.change = mask(&change);
                        kept.push(file);
                    }
                }
                if kept.is_empty() {
                    return Err(ReviewError::Unknown);
                }
                *files = kept;
                draft
            }
            DraftAction::Switch(scope) => {
                if scope == DraftScope::Global && !s.allows_global() {
                    return Err(ReviewError::Unknown);
                }
                let mut draft = s
                    .drafts
                    .iter()
                    .rev()
                    .find(|d| d.has(&scope))
                    .cloned()
                    .ok_or(ReviewError::NothingToReview)?;
                draft.select(match scope {
                    DraftScope::Project { .. } => Reach::Project,
                    DraftScope::Global => Reach::Global,
                })?;
                draft
            }
            DraftAction::Restore(number) => s
                .drafts
                .iter()
                .find(|d| d.number == number)
                .cloned()
                .ok_or(ReviewError::Unknown)?,
        };
        if !draft.global_files.is_empty() && !s.allows_global() {
            return Err(ReviewError::Unknown);
        }
        self.evidence_roots = self.evidence_folders();
        if !draft.project_files.is_empty() {
            let id = &draft.project.as_ref().ok_or(ReviewError::Unknown)?.id;
            let path = self.check_project(id, &folder(id).ok_or(ReviewError::Unknown)?)?;
            self.evidence_roots.insert(id.clone(), path.clone());
            self.project = Some(path);
        } else {
            // An original draft with global scope may still identify the project where the issue
            // first arose. Preserve that evidence on restore.
            self.project = draft
                .project
                .as_ref()
                .and_then(|p| self.evidence_roots.get(&p.id))
                .cloned();
        }
        let s = &mut self.suggestion;
        s.title = draft.title;
        s.cause = draft.cause;
        s.why = draft.why;
        s.unverified = draft.unverified;
        s.project = draft.project;
        s.reach = draft.reach;
        s.recommended = draft.reach;
        s.project_files = draft.project_files;
        s.global_files = draft.global_files;
        s.updated = now();
        s.record_draft(DraftAuthor::User);
        self.revised = true;
        Ok(s.clone())
    }
}

impl SuggestionDraft {
    /// A plan for one project can't apply to another project with the same name.
    pub(crate) fn has(&self, scope: &DraftScope) -> bool {
        match scope {
            DraftScope::Global => !self.global_files.is_empty(),
            DraftScope::Project { id } => {
                !self.project_files.is_empty() && self.project.as_ref().is_some_and(|p| &p.id == id)
            }
        }
    }

    /// Keeps only the files selected this time. The other plan remains available in the history.
    fn select(&mut self, reach: Reach) -> Result<(), ReviewError> {
        match reach {
            Reach::Global if !self.global_files.is_empty() => self.project_files.clear(),
            Reach::Project if !self.project_files.is_empty() => self.global_files.clear(),
            _ => return Err(ReviewError::Unknown),
        }
        self.reach = reach;
        Ok(())
    }
}

impl Reviews {
    /// Checks the revision shown in the older window and retrieves the actual location from the app
    /// snapshot by project ID in the same transaction.
    pub fn update_draft(
        &self,
        id: &str,
        revision: u32,
        action: DraftAction,
        folder: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Result<Suggestion, ReviewError> {
        let _scope = (self.work.reading.scope)();
        let _live = self.work.accepting()?;
        let updated = self.work.store.write(|book, _| {
            let entry = book.entry(id)?;
            entry.editable(revision)?;
            entry.update(action, folder)
        })?;
        self.work.notify();
        Ok(updated)
    }
}
