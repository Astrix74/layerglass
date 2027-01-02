//! Provides Swift with results from the rules layer. These include the sidebar project list,
//! effective kinds, files, and merged settings on a project page, who uses each item, whether
//! another tool reads it too, and search results. This layer checks access and merges preview rows.
//! The core handles configuration rules (`layerglass_core::rules`) and search
//! (`layerglass_core::search`) so other interfaces can reuse them.

use layerglass_core::model::{
    Language, ProjectConfiguration, ProjectRow, Query, ResultGroup, ScopeFacts, ScopeRelations,
    SetupDiagnostics, ShownSetup, TextHit, ToolId,
};
use layerglass_core::{rules, search};

use crate::{LayerglassError, Snapshot};

/// The result of a query for This Mac in the current window. Each entry in `scopes` includes the
/// tool and the ID of the setup actually in use.
#[derive(uniffi::Record)]
pub struct SetupView {
    /// Tools discovered alongside this configuration report and the local evidence for each.
    pub installations: Vec<layerglass_core::model::ToolInstallation>,
    /// The project row supports navigation. Closing the preview also requires the ID of the same
    /// access grant.
    pub preview: Option<crate::PreviewSession>,
    /// The effective setup and diagnostics for each tool in report order. The rules layer has
    /// already applied fallbacks for invalid preferences.
    pub scopes: Vec<SetupDiagnostics>,
    /// Project navigation after merging entries with the same path.
    pub projects: Vec<ProjectRow>,
    /// Backreferences and shared sources for the setups above.
    pub relations: ScopeRelations,
}

/// The result of one query for the current project. All IDs come from the same snapshot and set of
/// effective kinds.
#[derive(uniffi::Record)]
pub struct ProjectView {
    /// The order of project instructions, how complete the checks are, and who can invoke each
    /// skill.
    pub facts: ScopeFacts,
    pub configuration: ProjectConfiguration,
    /// References and sharing relationships for the same snapshot, setup, and project.
    pub relations: ScopeRelations,
}

#[uniffi::export]
impl Snapshot {
    /// Returns the sidebar project list. Merges entries for the same folder across tools.
    /// Previously used projects appear at the top in order of most recent use.
    pub fn project_rows(&self, shown: Vec<ShownSetup>) -> Vec<ProjectRow> {
        if !self.active() {
            return Vec::new();
        }
        let mut rows = rules::project_rows(self.scan.report(), &shown);
        if let Some(preview) = self.scan.preview_row() {
            if let Some(row) = rows.iter_mut().find(|row| row.id == preview.id) {
                row.preview = true;
            } else {
                rows.push(preview);
            }
        }
        rows
    }

    /// Verifies directory identity before returning a temporary project. Withholds stale navigation
    /// and query results if authorization has expired.
    pub fn setup_view(&self, shown: Vec<ShownSetup>) -> SetupView {
        let report = self.scan.report();
        let (scopes, relations) = rules::setup_context(report, &shown);
        let projects = self.project_rows(shown);
        if !self.current_access() {
            return SetupView {
                installations: vec![],
                preview: None,
                scopes: vec![],
                projects: vec![],
                relations: ScopeRelations {
                    used_by: vec![],
                    shared: vec![],
                    sources: vec![],
                },
            };
        }
        let preview = self.scan.preview_generation().and_then(|generation| {
            let row = projects.iter().find(|row| row.preview)?;
            Some(crate::PreviewSession {
                project: row.id.clone(),
                generation,
            })
        });
        SetupView {
            installations: self.scan.installations().to_vec(),
            preview,
            scopes,
            projects,
            relations,
        }
    }

    /// Builds the project view once for the UI. Never falls back to global configuration if the
    /// directory becomes invalid.
    pub fn project_view(
        &self,
        tool: ToolId,
        project: String,
        shown: Vec<ShownSetup>,
    ) -> Result<ProjectView, LayerglassError> {
        if !self.current_access() {
            return Err(LayerglassError::NotScanned);
        }
        let (configuration, relations) =
            rules::project_view(self.scan.report(), &shown, tool, &project).ok_or(
                LayerglassError::UnknownProject {
                    project: project.clone(),
                },
            )?;
        let facts = ScopeFacts::from_scope(
            &configuration.kinds,
            &configuration.diagnostics,
            configuration.settings.as_ref(),
        );
        if !self.current_access() {
            return Err(LayerglassError::NotScanned);
        }
        Ok(ProjectView {
            facts,
            configuration,
            relations,
        })
    }
}

impl Snapshot {
    /// Returns the visible setups whose files to search. If tool names narrow the search, includes
    /// only those tools. The caller passes these IDs and `query.file_words` to `search_text`.
    pub fn file_search_setups(&self, query: Query, shown: Vec<ShownSetup>) -> Vec<String> {
        if !self.active() {
            return Vec::new();
        }
        let scan = &self.scan;
        search::file_search_setups(scan.report(), &shown, &query)
    }

    /// Returns grouped search results. `hits` contains the lines `search_text` found for
    /// `query.file_words`. Results from the tool on screen (`near`) rank slightly higher. Kind
    /// headings use the UI language `language`. Empty input yields no results.
    pub fn search(
        &self,
        query: Query,
        hits: Vec<TextHit>,
        near: Option<ToolId>,
        language: Language,
        shown: Vec<ShownSetup>,
    ) -> Vec<ResultGroup> {
        if !self.current_access() {
            return Vec::new();
        }
        search::search_until(
            self.scan.report(),
            &shown,
            &query,
            &hits,
            near,
            language,
            &|| !self.active(),
        )
    }
}

/// Parses the search field into words to match, words to find in files, and filters based on tool
/// and kind names.
#[uniffi::export]
pub fn read_query(text: String) -> Query {
    search::read_query(&text)
}
