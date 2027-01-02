//! Searches the displayed setups and their projects for tools, kinds, items, files, projects, and
//! lines in files matching the user's input. Returns scored and grouped results to the interface.
//!
//! [`read_query`] parses the input. The window uses `SearchSelection::prepare` for names, then
//! `Scan::search_after_names` and `NameMatches::results` to merge file matches. The single-pass
//! path uses [`file_search_setups`], `Query::file_words`, `Scan::search_text_until`, and
//! [`search`]. This layer works from the report and supplied hits without accessing files. Tool
//! names and aliases come from `tools/`, and scopes come from `rules/`.
//!
//! - `matching.rs` measures how well a word matches text.
//! - `query.rs` parses the input and identifies terms that narrow the search.
//! - `entries.rs` defines searchable entries and their searchable text.
//! - `lines.rs` assigns lines found by the core to pages.
//! - `own_files.rs` identifies files whose matching lines get a score bonus.
//! - `rank.rs` scores, orders, and groups results.

/// Defines which tools, kinds, items, files, and projects the search can find and which text
/// matches each.
mod entries;
/// Determines which page a matching file line belongs to.
mod lines;
/// Scores a word against text and provides the comparison form.
mod matching;
/// Identifies the user's own files.
mod own_files;
/// Parses the input and recognizes terms that narrow the search.
mod query;
/// Scores, orders, and groups results.
mod rank;

use std::collections::HashSet;

use crate::model::{Language, Query, Report, ResultGroup, ShownSetup, TextHit, ToolId};
use crate::rules::shown_setup;

pub(crate) use matching::normalized;
pub(crate) use own_files::own_files;
pub use query::read_query;

/// Returns grouped search results. `shown` identifies the displayed setup for each tool. `hits`
/// contains the lines the reader core found in files using `query.file_words`. Results from `near`,
/// the tool on screen, rank slightly higher. Kind titles use the interface language `language`.
/// Empty input yields no results.
pub fn search(
    report: &Report,
    shown: &[ShownSetup],
    query: &Query,
    hits: &[TextHit],
    near: Option<ToolId>,
    language: Language,
) -> Vec<ResultGroup> {
    search_until(report, shown, query, hits, near, language, &|| false)
}

/// Searches sources, items, and file lines in order. Returns no partial results after the caller
/// cancels.
pub fn search_until(
    report: &Report,
    shown: &[ShownSetup],
    query: &Query,
    hits: &[TextHit],
    near: Option<ToolId>,
    language: Language,
    cancelled: &impl Fn() -> bool,
) -> Vec<ResultGroup> {
    SearchSelection {
        shown,
        range: SearchRange::All,
    }
    .rank(report, query, hits, near, language, cancelled)
}

/// The scope selected in the window before typing. Tool filters in the input can only narrow it
/// further.
#[derive(Clone, Copy)]
pub enum SearchRange<'a> {
    /// Searches across tools and all visible projects.
    All,
    Local,
    /// Keeps items inherited from this Mac and includes only the selected project.
    Project(&'a str),
}

/// Keeps configuration directories and projects consistent between name and text searches.
#[derive(Clone, Copy)]
pub struct SearchSelection<'a> {
    pub shown: &'a [ShownSetup],
    pub range: SearchRange<'a>,
}

impl SearchSelection<'_> {
    /// Avoids falling back to a broader scope when the project is no longer visible.
    pub(crate) fn visible(
        &self,
        report: &Report,
        cancelled: &impl Fn() -> bool,
    ) -> Option<HashSet<String>> {
        if matches!(self.range, SearchRange::Local) {
            return Some(HashSet::new());
        }
        let mut ids = visible_projects(report, self.shown, cancelled);
        if let SearchRange::Project(id) = self.range {
            ids.retain(|candidate| candidate == id);
            if ids.is_empty() {
                return None;
            }
        }
        Some(ids)
    }

    /// Restricts sources before ranking so matches with the same name in other scopes can't take up
    /// result slots.
    pub fn rank(
        &self,
        report: &Report,
        query: &Query,
        hits: &[TextHit],
        near: Option<ToolId>,
        language: Language,
        cancelled: &impl Fn() -> bool,
    ) -> Vec<ResultGroup> {
        self.prepare(report, query, near, language, cancelled)
            .map(|names| names.results(report, query, hits, cancelled))
            .unwrap_or_default()
    }

    /// Enumerates name candidates once per input. The text search reuses this scope and grouping
    /// without retaining original text or the query string.
    pub fn prepare(
        &self,
        report: &Report,
        query: &Query,
        near: Option<ToolId>,
        language: Language,
        cancelled: &impl Fn() -> bool,
    ) -> Option<NameMatches> {
        if cancelled() || (query.terms.is_empty() && !query.listing) {
            return None;
        }
        let projects = self.visible(report, cancelled)?;
        let project = match self.range {
            SearchRange::Project(id) => Some(id.to_owned()),
            _ => None,
        };
        let mut ranked = rank::Ranked::new();
        entries::visit(
            report,
            *self,
            language,
            &projects,
            &query.tools,
            cancelled,
            |entry| {
                if let Some(result) = rank::score_entry(&entry, query, near, cancelled) {
                    ranked.add(result);
                }
            },
        );
        (!cancelled()).then(|| NameMatches {
            shown: self.shown.to_vec(),
            projects,
            project,
            ranked,
        })
    }
}

/// A small set of high-scoring results and navigation IDs for this input, passed only between the
/// name and text stages.
pub struct NameMatches {
    pub(crate) shown: Vec<ShownSetup>,
    /// Verified IDs of visible projects so the text search doesn't rebuild the sidebar.
    pub(crate) projects: HashSet<String>,
    /// The selected project, if any. Inherited items open in that project too.
    pub(crate) project: Option<String>,
    /// Each group retains up to the display limit plus one candidate for the best match.
    ranked: rank::Ranked,
}

impl NameMatches {
    /// Combines name matches for this input with masked text matches from the same snapshot.
    /// Returns no partial results once the query goes stale.
    pub fn results(
        &self,
        report: &Report,
        query: &Query,
        hits: &[TextHit],
        cancelled: &impl Fn() -> bool,
    ) -> Vec<ResultGroup> {
        if cancelled() {
            return Vec::new();
        }
        let shown = &self.shown;
        let projects = &self.projects;
        // The name stage and queries without text matches can skip walking all sources again to
        // locate lines.
        let lines = if hits.is_empty() {
            Vec::new()
        } else {
            let Some(places) = lines::LinePlaces::new(
                report,
                shown,
                projects,
                self.project.as_deref(),
                &query.tools,
                cancelled,
            ) else {
                return Vec::new();
            };
            rank::line_results(
                hits,
                query,
                |hit| places.line(hit),
                |file| places.is_own(file),
                cancelled,
            )
        };
        if cancelled() {
            Vec::new()
        } else {
            let mut groups = self.ranked.clone().finish(lines);
            // Open inherited declarations and files found within a project in that same project
            // context.
            if let Some(id) = &self.project {
                for result in groups.iter_mut().flat_map(|group| &mut group.results) {
                    result.project = Some(id.to_owned());
                }
            }
            groups
        }
    }
}

/// Uses the same sidebar scope for text limits and navigation. All eligible tools determine project
/// visibility before the query filters tools.
fn visible_projects(
    report: &Report,
    shown: &[ShownSetup],
    cancelled: &impl Fn() -> bool,
) -> HashSet<String> {
    crate::rules::unsorted_rows(report, shown, cancelled)
        .into_iter()
        .map(|row| row.id)
        .collect()
}

/// Returns the setups whose files `Scan::search_text_until` should search. Includes the displayed
/// setups, restricted to the named tools if tool names narrow the search.
pub fn file_search_setups(report: &Report, shown: &[ShownSetup], query: &Query) -> Vec<String> {
    report
        .tools
        .iter()
        .filter(|tool| query.tools.is_empty() || query.tools.contains(&tool.id))
        .filter_map(|tool| shown_setup(tool, shown))
        .map(|setup| setup.id.clone())
        .collect()
}
