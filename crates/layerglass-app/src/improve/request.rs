//! Reads sessions for the scope and time range selected in the window and prepares a review
//! request.

use super::Improve;
use crate::sessions::{FoundSessions, SessionReading};
use crate::{LayerglassError, Snapshot};
use layerglass_core::{agents::Known, model::Report};
use layerglass_review::{
    Request, ReviewError,
    model::{ReviewPlace, ReviewProject, ReviewWindow, ReviewedSession, SessionProblem},
};
use std::collections::HashMap;

impl Improve {
    /// Reads only the original sessions if their IDs are available. For an automatic review that
    /// never got a session list, searches the original time range again.
    pub(super) fn reread(
        &self,
        snapshot: &Snapshot,
        place: &ReviewPlace,
        original: &[ReviewedSession],
        window: Option<ReviewWindow>,
    ) -> Result<Request, ReviewError> {
        let found = snapshot
            .sessions(
                place.setup.clone(),
                place.project.clone(),
                SessionReading::new(),
            )
            .map_err(session_error)?;
        let sessions = if original.is_empty() {
            let window = window.ok_or(ReviewError::NothingToReview)?;
            found
                .rows()
                .into_iter()
                .filter(|row| row.last_active.is_some_and(|time| time > window.after))
                .map(|row| row.id)
                .collect()
        } else {
            original.iter().map(|row| row.id.clone()).collect()
        };
        self.request(snapshot, &found, place.clone(), sessions, window)
    }

    /// Gets sessions and rules by project ID from the snapshot and checks that they all belong to
    /// the selected setup.
    pub(super) fn request(
        &self,
        snapshot: &Snapshot,
        found: &FoundSessions,
        place: ReviewPlace,
        sessions: Vec<String>,
        window: Option<ReviewWindow>,
    ) -> Result<Request, ReviewError> {
        let projects = self.read(snapshot, |scan| Ok(projects(scan.report(), &place.setup)))?;
        let reading = SessionReading::new();
        let mut chosen = Vec::new();
        for id in sessions {
            let session = found.read_whole(&id, &reading).map_err(session_error)?;
            if !Request::has_input(&session, window) {
                continue;
            }
            let folder = self.read(snapshot, |_| {
                Ok(session.matching_project(|id| match &place.project {
                    Some(expected) => id == expected,
                    None => projects.iter().any(|p| p.id == id),
                }))
            })?;
            if place.project.is_some() && folder.is_none() {
                return Err(ReviewError::Unknown);
            }
            let project = projects.iter().find(|p| Some(&p.id) == folder.as_ref());
            let title = session.summary().title;
            chosen.push((
                ReviewedSession {
                    id,
                    title,
                    project: project.cloned(),
                },
                session,
            ));
        }
        if chosen.is_empty() {
            return Err(ReviewError::NothingToReview);
        }
        let mut within: Vec<String> = match &place.project {
            Some(project) => vec![project.clone()],
            None => chosen
                .iter()
                .filter_map(|(session, _)| Some(session.project.as_ref()?.id.clone()))
                .collect(),
        };
        within.sort();
        within.dedup();
        let (agent, known, folders, own_files) = self.read(snapshot, |scan| {
            let agent = scan
                .agent(&place.setup, place.project.as_deref())
                .ok_or(ReviewError::NoProgram)?;
            let home = self.machine.roots.display(&agent.home);
            if agent.tool != place.tool
                || chosen
                    .iter()
                    .any(|(_, session)| session.info().home != home)
            {
                return Err(ReviewError::Unknown);
            }
            let mut lists = Vec::new();
            let mut own_files = HashMap::new();
            let mut folders = HashMap::new();
            for project in &within {
                lists.push((project.clone(), scan.known(&place.setup, Some(project))));
                if let Some(folder) = scan.project_folder(&place.setup, project) {
                    folders.insert(project.clone(), folder);
                    own_files.insert(project.clone(), scan.own_files(&place.setup, Some(project)));
                }
            }
            let known = if within.is_empty() {
                scan.known(&place.setup, None)
            } else {
                Known::across(lists)
            };
            Ok((agent, known, folders, own_files))
        })?;
        if place
            .project
            .as_ref()
            .is_some_and(|project| !folders.contains_key(project))
        {
            return Err(ReviewError::Unknown);
        }
        if !found.usable() {
            return Err(ReviewError::Unknown);
        }
        Ok(Request {
            place,
            agent,
            folders,
            sessions: chosen,
            known,
            own_files,
            automatic: window.is_some(),
        })
    }
}

/// Reports the same reasons for read failures when reviewing and viewing sessions. A busy session
/// database doesn't trigger the scheduled retry used for a busy tool.
pub(super) fn session_error(error: LayerglassError) -> ReviewError {
    use LayerglassError as Error;
    use layerglass_core::mask;
    let problem = match error {
        Error::NotScanned | Error::UnknownProject { .. } => return ReviewError::Unknown,
        Error::SessionGone => SessionProblem::Gone,
        Error::SessionDatabaseBusy => SessionProblem::DatabaseBusy,
        Error::SessionDatabaseTooLarge => SessionProblem::DatabaseTooLarge,
        Error::SessionCopyFailed { detail } => SessionProblem::CopyFailed {
            detail: mask(&detail),
        },
        Error::NotText { path } => SessionProblem::NotText { path: mask(&path) },
        Error::DirectoryUnavailable { path } => {
            SessionProblem::DirectoryUnavailable { path: mask(&path) }
        }
        Error::FileChanged { path } => SessionProblem::FileChanged { path: mask(&path) },
        _ => SessionProblem::RecordsUnreadable,
    };
    ReviewError::Session(problem)
}

/// Lists the projects in a setup.
fn projects(report: &Report, setup: &str) -> Vec<ReviewProject> {
    let setups = report.tools.iter().flat_map(|tool| &tool.setups);
    setups
        .filter(|found| found.id == setup)
        .flat_map(|found| &found.projects)
        .map(|project| ReviewProject {
            id: project.id.clone(),
            name: project.name.clone(),
        })
        .collect()
}
