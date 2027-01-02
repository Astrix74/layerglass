//! Assigns each line found by the reader core to a page. Files read by the displayed setup go on
//! the tool page. Other files go on the page of the project that reads them. Also tracks the user's
//! own files so their lines receive a score bonus.
//!
//! The file's project, tool, and visible scope determine where a matching line opens.

use std::collections::{HashMap, HashSet};

use super::entries::result;
use super::matching::is_space;
use super::own_files;
use crate::model::{Found, Report, SearchResult, Setup, ShownSetup, TextHit, ToolId};
use crate::rules::shown_setup;

/// The minimum line length in UTF-16 units for inclusion. A character or two gives little context.
const LINE_MIN: usize = 2;

/// Tracks which page each matching line belongs to and which files are the user's own.
pub(super) struct LinePlaces<'r> {
    /// Maps a file ID to a tool and optional project page. Files read by the displayed setup go on
    /// the tool page. Others go on the page of the project that reads them.
    places: HashMap<&'r str, (ToolId, Option<&'r str>)>,
    /// The user's own files contain items that didn't come from plugins. Lines from these files
    /// get a bonus over otherwise equal matches from plugins.
    own: HashSet<&'r str>,
    /// Each file's version in this report.
    revisions: HashMap<&'r str, &'r str>,
}

impl<'r> LinePlaces<'r> {
    /// Determines each file's page from `shown`, the setups currently on screen.
    pub(super) fn new(
        report: &'r Report,
        shown: &[ShownSetup],
        listed: &HashSet<String>,
        selected: Option<&str>,
        tools: &[ToolId],
        cancelled: &impl Fn() -> bool,
    ) -> Option<Self> {
        let shown_setups: Vec<(ToolId, &Setup)> = report
            .tools
            .iter()
            // Several tools may use the same file ID. Restrict the scope before choosing which page
            // interprets its contents.
            .filter(|tool| tools.is_empty() || tools.contains(&tool.id))
            .filter_map(|tool| {
                shown_setup(tool, shown)
                    .filter(|setup| {
                        selected
                            .is_none_or(|id| crate::rules::project_at(tool, setup, id).is_some())
                    })
                    .map(|setup| (tool.id, setup))
            })
            .collect();
        let mut places: HashMap<&str, (ToolId, Option<&str>)> = HashMap::new();
        // Map only files the project can still navigate to. Reject stale text matches from outside
        // the project.
        let mut allowed = HashMap::new();
        if let Some(id) = selected {
            for (tool, setup) in &shown_setups {
                let project = setup.projects.iter().find(|p| p.id == id)?;
                let files = crate::rules::effective_files(setup, project)
                    .into_iter()
                    .map(|f| f.file)
                    .collect::<HashSet<_>>();
                allowed.insert(*tool, files);
            }
        }
        let visible =
            |tool: &ToolId, file: &str| allowed.get(tool).is_none_or(|ids| ids.contains(file));
        // Add tool pages before project pages so files read by both go on the tool page.
        for (tool, setup) in &shown_setups {
            for file in &setup.files {
                if cancelled() {
                    return None;
                }
                if visible(tool, &file.file) {
                    places.entry(file.file.as_str()).or_insert((*tool, None));
                }
            }
        }
        // Only sidebar projects have pages. Include existing folders that were used, explicitly
        // trusted, or selected for preview. Other matches have no page to open.
        for (tool, setup) in &shown_setups {
            if !report
                .tools
                .iter()
                .any(|t| t.id == *tool && t.has_project_context())
            {
                continue;
            }
            for project in &setup.projects {
                if cancelled() {
                    return None;
                }
                if project.gone || !listed.contains(&project.id) {
                    continue;
                }
                for file in &project.files {
                    if cancelled() {
                        return None;
                    }
                    if !visible(tool, &file.file) {
                        continue;
                    }
                    places
                        .entry(file.file.as_str())
                        .or_insert((*tool, Some(project.id.as_str())));
                }
            }
        }
        let own = own_files(
            shown_setups.iter().map(|(_, setup)| *setup),
            Some(listed),
            cancelled,
        );
        let revisions = report
            .files
            .iter()
            .take_while(|_| !cancelled())
            .map(|file| (file.id.as_str(), file.revision.as_str()))
            .collect();
        (!cancelled()).then_some(Self {
            places,
            own,
            revisions,
        })
    }

    /// Turns a line found by the reader core into an unscored result. Returns `None` if no visible
    /// page contains the file, its revision changed, or the line is too short.
    pub(super) fn line(&self, hit: &TextHit) -> Option<SearchResult> {
        if self.revisions.get(hit.file.as_str()).copied() != Some(hit.revision.as_str()) {
            return None;
        }
        // Trim the byte order mark at the start of the file too. Otherwise it appears in the first
        // line's title and shifts the match by one.
        let title = hit.text.trim_matches(is_space);
        if title.encode_utf16().count() < LINE_MIN {
            return None;
        }
        let &(tool, project) = self.places.get(hit.file.as_str())?;
        let mut shown = result(Found::Line, tool, title);
        shown.project = project.map(str::to_owned);
        shown.file = Some(hit.file.clone());
        shown.line = Some(hit.line);
        shown.revision = Some(hit.revision.clone());
        Some(shown)
    }

    /// Checks whether the file is one of the user's own.
    pub(super) fn is_own(&self, file: &str) -> bool {
        self.own.contains(file)
    }
}
