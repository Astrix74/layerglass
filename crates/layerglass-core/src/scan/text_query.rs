//! Selects visible files from the same snapshot for direct queries and the window's two-stage
//! search. The search module manages text caching and masking.
use super::Scan;
use crate::model::TextSearch;
use std::collections::HashSet;

impl Scan {
    /// Searches within the snapshot. The window supplies the full sidebar selection. Callers
    /// reading text directly by configuration ID can omit the page filter. Each call can
    /// independently cancel its file traversal.
    pub fn search_text_until(
        &self,
        setups: &[String],
        words: &[String],
        selection: Option<crate::search::SearchSelection<'_>>,
        cancelled: impl Fn() -> bool,
    ) -> TextSearch {
        // Exclude projects without a navigation target first so they can't use up slots for text
        // matches or trigger unrelated version refreshes.
        let visible = match selection {
            Some(selection) => {
                let Some(ids) = selection.visible(&self.report, &cancelled) else {
                    return TextSearch::default();
                };
                Some(ids)
            }
            None => None,
        };
        let selected = match selection.map(|scope| scope.range) {
            Some(crate::search::SearchRange::Project(id)) => Some(id),
            _ => None,
        };
        self.search_visible(setups, words, visible.as_ref(), selected, cancelled)
    }

    /// Checks only projects verified during the name search when the app runs its deferred text
    /// search.
    pub fn search_after_names(
        &self,
        names: &crate::search::NameMatches,
        query: &crate::model::Query,
        cancelled: impl Fn() -> bool,
    ) -> TextSearch {
        let setups = crate::search::file_search_setups(&self.report, &names.shown, query);
        self.search_visible(
            &setups,
            &query.file_words,
            Some(&names.projects),
            names.project.as_deref(),
            cancelled,
        )
    }

    /// Shares all filtering, prioritization, and cancellation logic for registered files.
    fn search_visible(
        &self,
        setups: &[String],
        words: &[String],
        visible: Option<&HashSet<String>>,
        selected: Option<&str>,
        cancelled: impl Fn() -> bool,
    ) -> TextSearch {
        if cancelled() || !self.access_current() {
            return TextSearch::default();
        }
        let cancelled = || cancelled() || !self.access_active();
        if words.is_empty() || setups.is_empty() {
            return TextSearch::default();
        }
        // Filter out tools ineligible for this project first so local files don't consume the text
        // search budget.
        let eligible;
        let setups = if let Some(id) = selected {
            eligible = self
                .report
                .tools
                .iter()
                .flat_map(|tool| {
                    tool.setups
                        .iter()
                        .filter(move |setup| crate::rules::project_at(tool, setup, id).is_some())
                })
                .filter(|setup| setups.contains(&setup.id))
                .map(|s| s.id.clone())
                .collect::<Vec<_>>();
            eligible.as_slice()
        } else {
            setups
        };
        // Reuse the same setups at each stage.
        let asked = || {
            self.report
                .tools
                .iter()
                .flat_map(|t| &t.setups)
                .filter(|s| setups.contains(&s.id))
        };
        // Filter by the merge result before allocating space for matching lines and cached text.
        // Exclude personal sources that no longer apply from the text search.
        let allowed = selected.map(|id| {
            asked()
                .take_while(|_| !cancelled())
                .flat_map(|setup| {
                    setup
                        .projects
                        .iter()
                        .filter(move |p| p.id == id)
                        .flat_map(move |p| crate::rules::effective_files(setup, p))
                })
                .map(|f| f.file)
                .collect::<HashSet<_>>()
        });
        let own = crate::search::own_files(asked(), visible, &cancelled);
        // Separate the two groups in scan order and search the user's own files first. Deduplicate
        // each file once without sorting the entire table.
        let mut seen = HashSet::new();
        let mut personal = Vec::new();
        let mut plugins = Vec::new();
        let in_projects = self
            .report
            .tools
            .iter()
            .filter(|tool| visible.is_none() || tool.has_project_context())
            .flat_map(|tool| &tool.setups)
            .filter(|setup| setups.contains(&setup.id))
            .flat_map(|setup| &setup.projects)
            .take_while(|_| !cancelled())
            .filter(|project| visible.is_none_or(|ids| !project.gone && ids.contains(&project.id)))
            .flat_map(|project| &project.files);
        for file in asked().flat_map(|s| &s.files).chain(in_projects) {
            if cancelled() {
                return TextSearch::default();
            }
            let id = file.file.as_str();
            if allowed.as_ref().is_none_or(|ids| ids.contains(id)) && seen.insert(id) {
                if own.contains(id) {
                    personal.push(id);
                } else {
                    plugins.push(id);
                }
            }
        }
        let result = self.texts.find(
            &self.files,
            self.preferences.as_ref(),
            personal.into_iter().chain(plugins),
            words,
            &cancelled,
        );
        if cancelled() || !self.access_current() {
            TextSearch::default()
        } else {
            result
        }
    }
}
