//! If the user hasn't selected a scope from the menu, the tool can choose once among verified
//! targets based on the user's request for this turn.

use crate::{
    ReviewError,
    model::{DraftScope, Reach, ReviewProject, Suggestion},
    store::Entry,
};
use layerglass_core::{
    agents::{Agent, Known},
    local_path,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// A read-only run uses the program, directory, and existing configuration from a single scope.
pub struct DialogueTarget {
    pub agent: Agent,
    pub folder: PathBuf,
    pub known: Known,
}

/// The app resolves the selected scope again from the authorized snapshot.
type Resolve = dyn Fn(Option<&str>) -> Result<DialogueTarget, ReviewError> + Send + Sync;

/// The app resolves the tool, directory, and existing configuration from the authorized snapshot.
/// The user can select only an existing project ID.
pub struct DialogueRequest {
    pub shown: Suggestion,
    pub source: Reach,
    pub agent: Agent,
    pub scope: Option<DraftScope>,
    pub folder: PathBuf,
    pub known: Known,
    pub message: String,
    /// Projects from the user's quotes that are still in the snapshot. Their directories are
    /// checked again before sending.
    pub projects: BTreeMap<String, PathBuf>,
    pub resolve: Arc<Resolve>,
    pub active: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl DialogueRequest {
    /// Uses the plan currently shown on the card unless the user selects a scope separately.
    pub(crate) fn reach(&self) -> Reach {
        match self.scope {
            Some(DraftScope::Global) => Reach::Global,
            Some(DraftScope::Project { .. }) => Reach::Project,
            None => self.source,
        }
    }

    /// Takes project names and IDs only from verified evidence.
    pub(crate) fn target(&self) -> Option<&ReviewProject> {
        let id = match &self.scope {
            Some(DraftScope::Project { id }) => id,
            None if self.source == Reach::Project => &self.shown.project.as_ref()?.id,
            _ => return None,
        };
        self.shown
            .quotes
            .iter()
            .filter_map(|q| q.session.project.as_ref())
            .find(|p| &p.id == id)
    }

    /// Checks authorization and the directory before queuing, running, and saving to guard against
    /// redirected links and older versions overwriting newer drafts.
    pub(super) fn check(&self, entry: &Entry) -> Result<(), ReviewError> {
        let old = &entry.suggestion;
        if !old.same_draft(&self.shown) {
            return Err(ReviewError::SuggestionChanged);
        }
        if self.agent.tool != old.tool
            || local_path(&self.agent.home)? != entry.home
            || !(self.active)()
        {
            return Err(ReviewError::Unknown);
        }
        match self.reach() {
            Reach::Project => {
                let target = self.target().ok_or(ReviewError::Unknown)?;
                entry.check_project(&target.id, &self.folder)?;
            }
            Reach::Global if !old.allows_global() || local_path(&self.folder)? != entry.home => {
                return Err(ReviewError::Unknown);
            }
            Reach::Global => {}
        }
        Ok(())
    }

    /// Requires a candidate actually sent to the tool. The tool can't substitute a directory with
    /// the same name or override the user's menu selection.
    pub(crate) fn permits(&self, scope: &DraftScope) -> bool {
        self.scope.is_none()
            && match scope {
                DraftScope::Global => self.source != Reach::Global && self.shown.allows_global(),
                DraftScope::Project { id } => {
                    self.projects.contains_key(id) && self.target().is_none_or(|p| p.id != *id)
                }
            }
    }

    /// Fetches new run parameters from the snapshot. Closing the current window leaves authorized
    /// work unaffected. Directories whose access has been revoked remain unavailable.
    pub(super) fn redirect(&mut self, entry: &Entry, scope: DraftScope) -> Result<(), ReviewError> {
        self.check(entry)?;
        if !self.permits(&scope) {
            return Err(ReviewError::Unknown);
        }
        let (project, expected) = match &scope {
            DraftScope::Global => (None, None),
            DraftScope::Project { id } => {
                let folder =
                    entry.check_project(id, self.projects.get(id).ok_or(ReviewError::Unknown)?)?;
                (Some(id.as_str()), Some(folder))
            }
        };
        let target = (self.resolve)(project)?;
        if let Some(folder) = expected
            && local_path(&target.folder)? != folder
        {
            return Err(ReviewError::Unknown);
        }
        self.scope = Some(scope);
        self.agent = target.agent;
        self.folder = target.folder;
        self.known = target.known;
        self.check(entry)
    }
}
