//! The window API for discussing suggestions and editing drafts locally. The UI passes a snapshot,
//! IDs, revisions, scope choices, and text. The snapshot resolves project paths.

use super::{Improve, ImproveError, Snapshot};
use layerglass_review::{
    DialogueRequest, DialogueTarget, DraftAction, ReviewError,
    model::{DraftScope, Reach, Suggestion},
};
use std::sync::{Arc, atomic::Ordering};

/// Allows registered tasks to continue after a window closes. Tasks stop if the client changes,
/// directory access is revoked, or the temporary project becomes invalid.
pub(super) fn authorized(snapshot: &Snapshot) -> bool {
    snapshot.access.load(Ordering::Acquire) == snapshot.generation && snapshot.scan.access_current()
}

/// Gets the program, resolved directory, and rules to load from the same target. The backend keeps
/// using the original snapshot even when it switches scopes.
fn target(
    scan: &layerglass_core::Scan,
    setup: &str,
    project: Option<&str>,
) -> Result<DialogueTarget, ReviewError> {
    let folder = project
        .map(|id| scan.project_folder(setup, id).ok_or(ReviewError::Unknown))
        .transpose()?;
    let agent = scan.agent(setup, project).ok_or(ReviewError::NoProgram)?;
    Ok(DialogueTarget {
        folder: folder.unwrap_or_else(|| agent.home.clone()),
        agent,
        known: scan.known(setup, project),
    })
}

impl Improve {
    /// Rejects stale drafts before looking up the project or program. The backend checks again when
    /// registering the task.
    fn current_draft(&self, id: &str, revision: u32) -> Result<Suggestion, ImproveError> {
        let current = self.reviews.suggestion(id).ok_or(ImproveError::Gone)?;
        if current.revision != revision {
            return Err(ImproveError::SuggestionChanged);
        }
        Ok(current)
    }

    /// Updates a draft locally without requiring the tool to be installed or started. Only a
    /// snapshot with valid authorization can resolve the project path.
    fn update_draft(
        &self,
        snapshot: &Snapshot,
        id: &str,
        revision: u32,
        action: DraftAction,
    ) -> Result<Suggestion, ImproveError> {
        let current = self.current_draft(id, revision)?;
        if !snapshot.active() {
            return Err(ImproveError::Gone);
        }
        Ok(self.reviews.update_draft(id, revision, action, |project| {
            if !snapshot.active() {
                return None;
            }
            snapshot.scan.project_folder(&current.setup, project)
        })?)
    }
}

#[uniffi::export]
impl Improve {
    /// Returns the turn ID immediately after submission. If no scope is specified, uses the plan
    /// currently shown on the card.
    pub fn send_message(
        &self,
        snapshot: Arc<Snapshot>,
        suggestion: String,
        revision: u32,
        source: Reach,
        scope: Option<DraftScope>,
        message: String,
    ) -> Result<u32, ImproveError> {
        let shown = self.current_draft(&suggestion, revision)?;
        let project = match &scope {
            Some(DraftScope::Project { id }) => Some(id.as_str()),
            None if source == Reach::Project => Some(
                shown
                    .project
                    .as_ref()
                    .ok_or(ImproveError::Gone)?
                    .id
                    .as_str(),
            ),
            _ => None,
        };
        let setup = shown.setup.clone();
        if project.is_some_and(|id| {
            !shown
                .quotes
                .iter()
                .any(|q| q.session.project.as_ref().is_some_and(|p| p.id == id))
        }) {
            return Err(ImproveError::Gone);
        }
        let (
            DialogueTarget {
                agent,
                folder,
                known,
            },
            projects,
        ) = self.read(&snapshot, |scan| {
            let mut projects = std::collections::BTreeMap::new();
            if scope.is_none() {
                for project in shown
                    .quotes
                    .iter()
                    .filter_map(|q| q.session.project.as_ref())
                {
                    if !projects.contains_key(&project.id)
                        && let Some(folder) = scan.project_folder(&setup, &project.id)
                    {
                        projects.insert(project.id.clone(), folder);
                    }
                }
            }
            Ok((target(scan, &setup, project)?, projects))
        })?;
        let source_snapshot = snapshot.clone();
        Ok(self.reviews.send_message(DialogueRequest {
            shown,
            source,
            scope,
            message,
            agent,
            folder,
            known,
            projects,
            resolve: Arc::new(move |project| {
                if !authorized(&source_snapshot) {
                    return Err(ReviewError::Unknown);
                }
                target(&source_snapshot.scan, &setup, project)
            }),
            active: Arc::new(move || authorized(&snapshot)),
        })?)
    }

    /// Stops only the specified turn. Returns whether it was still queued or running.
    pub fn cancel_message(&self, suggestion: String, turn: u32) -> bool {
        self.reviews.cancel_message(&suggestion, turn)
    }

    /// Pairs each text entry with the corresponding file in the selected plan. `None` drops that
    /// file from the draft.
    pub fn edit_draft(
        &self,
        snapshot: Arc<Snapshot>,
        suggestion: String,
        revision: u32,
        source: Reach,
        changes: Vec<Option<String>>,
    ) -> Result<Suggestion, ImproveError> {
        self.update_draft(
            &snapshot,
            &suggestion,
            revision,
            DraftAction::Edit { source, changes },
        )
    }

    /// Uses the latest existing edits for this scope. If there are none, the user decides whether
    /// to message the tool for a draft.
    pub fn switch_scope(
        &self,
        snapshot: Arc<Snapshot>,
        suggestion: String,
        revision: u32,
        scope: DraftScope,
    ) -> Result<Suggestion, ImproveError> {
        self.update_draft(&snapshot, &suggestion, revision, DraftAction::Switch(scope))
    }

    /// Saves the specified revision as a new draft.
    pub fn restore_draft(
        &self,
        snapshot: Arc<Snapshot>,
        suggestion: String,
        revision: u32,
        draft: u32,
    ) -> Result<Suggestion, ImproveError> {
        self.update_draft(
            &snapshot,
            &suggestion,
            revision,
            DraftAction::Restore(draft),
        )
    }
}
