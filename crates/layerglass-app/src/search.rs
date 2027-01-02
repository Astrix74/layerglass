//! Shares visible projects and name rankings for the lifetime of one query. Neither the snapshot
//! nor a cache retains them after completion or cancellation.
use crate::{FileSearch, Snapshot};
use layerglass_core::{
    model::{Language, Query, ResultGroup, ShownSetup, ToolId},
    search::NameMatches,
};
use std::sync::{Arc, atomic::Ordering};

/// Releases the query and results when the window leaves search. The original cancellation token
/// stops unfinished text processing.
#[derive(uniffi::Object)]
pub struct PendingSearch {
    /// The cancellation token for this query.
    operation: Arc<FileSearch>,
    /// The snapshot the window used when input began.
    snapshot: Arc<Snapshot>,
    /// Search terms for this query only. Each input is parsed once.
    query: Query,
    /// Visible projects and the best name matches in each group.
    matches: NameMatches,
}

/// Returns only visible groups and refresh hints to the window after a text search. The hit list
/// doesn't need to cross the bridge and back.
#[derive(uniffi::Record)]
pub struct SearchPage {
    /// Combined name and text matches.
    pub groups: Vec<ResultGroup>,
    /// A source changed, so the window should refresh the report.
    pub changed_files: bool,
}

#[uniffi::export]
impl FileSearch {
    /// Applies tool and project filters before any result limits. Returns `None` if canceled or if
    /// the project is invalid.
    pub fn prepare(
        self: Arc<Self>,
        snapshot: Arc<Snapshot>,
        mut query: Query,
        near: Option<ToolId>,
        language: Language,
        shown: Vec<ShownSetup>,
    ) -> Option<Arc<PendingSearch>> {
        let report = snapshot.scan.report();
        let selection = self.selection(&mut query, &shown)?;
        let matches = selection.prepare(report, &query, near, language, &|| {
            self.cancelled.load(Ordering::Relaxed) || !snapshot.active()
        })?;
        Some(Arc::new(PendingSearch {
            operation: self,
            snapshot,
            query,
            matches,
        }))
    }
}

impl PendingSearch {
    /// Discards results if the snapshot was revoked or the input was replaced.
    fn cancelled(&self) -> bool {
        self.operation.cancelled.load(Ordering::Relaxed) || !self.snapshot.active()
    }
}

#[uniffi::export]
impl PendingSearch {
    /// Returns name matches immediately without waiting for file reads.
    pub fn names(&self) -> Vec<ResultGroup> {
        if self.cancelled() || !self.snapshot.current_access() {
            return vec![];
        }
        self.matches
            .results(self.snapshot.scan.report(), &self.query, &[], &|| {
                self.cancelled()
            })
    }

    /// Reads registered local files only after the user pauses and merges results in Rust.
    pub fn complete(&self) -> SearchPage {
        if self.cancelled() {
            return SearchPage {
                groups: Vec::new(),
                changed_files: !self.snapshot.active()
                    && !self.operation.cancelled.load(Ordering::Relaxed),
            };
        }
        let _scope = self.snapshot.read_scope();
        let scan = &self.snapshot.scan;
        let hits = scan.search_after_names(&self.matches, &self.query, || self.cancelled());
        SearchPage {
            groups: self
                .matches
                .results(scan.report(), &self.query, &hits.hits, &|| self.cancelled()),
            // Revoking directory access requires clearing name matches and the current project.
            // Canceling a query shouldn't trigger a refresh.
            changed_files: (hits.changed_files || !self.snapshot.active())
                && !self.operation.cancelled.load(Ordering::Relaxed),
        }
    }
}
