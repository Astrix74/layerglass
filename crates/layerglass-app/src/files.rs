//! Opens files by ID, searches file contents, and reveals individual masked secrets. All three
//! operations use the snapshot that receives the call. Swift supplies IDs from that snapshot's
//! report. The core resolves each ID to a path that stays in Rust.

use layerglass_core::model::{
    DirectoryPage, FilePage, FileView, Language, Query, ResultGroup, ShownSetup, TextHit,
    TextSearch, ToolId,
};
use layerglass_core::search::{SearchRange, SearchSelection};

use crate::{LayerglassError, Snapshot};

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// A cancellation token unique to this search. Canceling an old query leaves later queries in the
/// same window running.
#[derive(uniffi::Object)]
pub struct FileSearch {
    /// The UI sets this flag when it closes the search or changes the query.
    pub(super) cancelled: AtomicBool,
    /// Searches in This Mac or a project stay within the current tool. With no selection, the
    /// search covers all scopes.
    scope: Option<(ToolId, Option<String>)>,
}

#[uniffi::export]
impl FileSearch {
    /// Creates a separate cancellation flag for this query.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            scope: None,
        })
    }

    /// Uses the current tool and an optional project. The rules layer rejects stale project IDs.
    #[uniffi::constructor]
    pub fn scoped(tool: ToolId, project: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            scope: Some((tool, project)),
        })
    }

    /// Stops pending file reads and matching.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

// Rust uses single-pass reading and ranking only to compare results with the two-stage search. The
// window no longer sends the full set of text hits back across the bridge.
impl FileSearch {
    /// Ranks results for the current query by name, source, and optional text matches. Rapid typing
    /// or closing the search can interrupt candidate generation and scoring.
    pub fn rank(
        &self,
        snapshot: Arc<Snapshot>,
        query: Query,
        hits: Vec<TextHit>,
        near: Option<ToolId>,
        language: Language,
        shown: Vec<ShownSetup>,
    ) -> Vec<ResultGroup> {
        let mut query = query;
        let Some(selection) = self.selection(&mut query, &shown) else {
            return Vec::new();
        };
        if !snapshot.current_access() {
            return Vec::new();
        }
        let ranked = selection.rank(
            snapshot.scan.report(),
            &query,
            &hits,
            near,
            language,
            &|| self.cancelled.load(Ordering::Relaxed) || !snapshot.active(),
        );
        if snapshot.active() && !self.cancelled.load(Ordering::Relaxed) {
            ranked
        } else {
            Vec::new()
        }
    }

    /// Identifies projects reachable from the sidebar, then selects tools based on the query and
    /// searches the masked contents of files registered in this snapshot.
    pub fn run(&self, snapshot: Arc<Snapshot>, query: Query, shown: Vec<ShownSetup>) -> TextSearch {
        if !snapshot.active() {
            return TextSearch::default();
        }
        let _scope = snapshot.read_scope();
        let mut query = query;
        let Some(selection) = self.selection(&mut query, &shown) else {
            return TextSearch::default();
        };
        let setups =
            layerglass_core::search::file_search_setups(snapshot.scan.report(), &shown, &query);
        let result =
            snapshot
                .scan
                .search_text_until(&setups, &query.file_words, Some(selection), || {
                    self.cancelled.load(Ordering::Relaxed) || !snapshot.active()
                });
        if snapshot.active() && !self.cancelled.load(Ordering::Relaxed) {
            result
        } else {
            TextSearch::default()
        }
    }
}

impl FileSearch {
    /// Restricts the search by both tool and project before applying the file read budget and the
    /// limit on name matches.
    pub(super) fn selection<'a>(
        &'a self,
        query: &mut Query,
        shown: &'a [ShownSetup],
    ) -> Option<SearchSelection<'a>> {
        let range = match &self.scope {
            None => SearchRange::All,
            Some((tool, project)) => {
                if !query.tools.is_empty() && !query.tools.contains(tool) {
                    return None;
                }
                query.tools = vec![*tool];
                project
                    .as_deref()
                    .map_or(SearchRange::Local, SearchRange::Project)
            }
        };
        Some(SearchSelection { shown, range })
    }
}

/// A local file reference from an expanded resource directory. Only the Rust core can create one.
#[derive(uniffi::Object)]
pub struct ResourceFile {
    /// The verified component root and file entry. Retains neither the scan report nor the file
    /// contents.
    source: layerglass_core::ResourceReference,
}

#[uniffi::export]
impl Snapshot {
    /// Returns a short, fully masked preview from the start of this snapshot's file while the full
    /// annotations are being prepared. Doesn't expose raw text at arbitrary offsets.
    pub fn file_preview(&self, id: String) -> Result<Option<String>, LayerglassError> {
        self.checked_read(|| self.scan.file_preview(&id))
    }

    /// Continues browsing a resource directory registered in this snapshot. The API accepts no
    /// arbitrary paths outside the directory.
    pub fn directory_page(
        &self,
        id: String,
        offset: u64,
    ) -> Result<DirectoryPage, LayerglassError> {
        self.checked_read(|| self.scan.directory_page(&id, offset))
    }

    /// Gets a minimal reference when the user opens a directory entry. Looks up only registered IDs
    /// and doesn't access the disk.
    pub fn resource_file(
        &self,
        root: String,
        id: String,
    ) -> Result<Arc<ResourceFile>, LayerglassError> {
        self.scan
            .resource_reference(&root, &id)
            .map_err(LayerglassError::from)
            .map(|source| Arc::new(ResourceFile { source }))
    }

    /// Opens a previously selected file under this snapshot's component root. Can open directly to
    /// the page shown before the refresh.
    pub fn resource_page(
        &self,
        file: Arc<ResourceFile>,
        index: u64,
        reveal: bool,
    ) -> Result<FilePage, LayerglassError> {
        self.checked_read(|| self.scan.resource_page(&file.source, index, reveal))
    }

    /// Opens a section of the local source text. Explicitly revealing secrets applies only to the
    /// current file for this request.
    pub fn file_page(
        &self,
        id: String,
        index: u64,
        reveal: bool,
    ) -> Result<FilePage, LayerglassError> {
        self.checked_read(|| self.scan.file_page(&id, index, reveal))
    }

    /// Returns the full file with secrets masked, all annotations, and syntax highlighting. `id` is
    /// the file ID from this snapshot's report. The file is read again, so its contents must still
    /// match the version registered in the snapshot. The tool opening the file (`tool`) determines
    /// how Markdown imports are marked.
    pub fn read_file(&self, id: String, tool: Option<ToolId>) -> Result<FileView, LayerglassError> {
        self.checked_read(|| self.scan.read_file_for_tool(&id, tool))
    }

    /// Rereads a masked value from the file when the user asks to see it and retains nothing.
    /// `file` is the file ID, `index` is the secret's index starting at 0, and `revision` is the
    /// version the user is viewing (`FileView.revision`). Refuses to reveal the value if the file
    /// has changed since then.
    pub fn reveal_secret(
        &self,
        file: String,
        index: u32,
        revision: String,
    ) -> Result<String, LayerglassError> {
        self.checked_read(|| self.scan.reveal_secret(&file, index, &revision))
    }
}

impl Snapshot {
    /// Returns lines containing every search word from the files read for these setups, with
    /// secrets masked. `setups` contains setup IDs and `words` contains the words exactly as typed.
    /// The first call takes longer because it reads the files.
    pub fn search_text(&self, setups: Vec<String>, words: Vec<String>) -> Vec<TextHit> {
        self.search_text_report(setups, words).hits
    }

    /// Returns matches along with warnings about stale sources so the UI can refresh the report for
    /// the current query.
    pub fn search_text_report(&self, setups: Vec<String>, words: Vec<String>) -> TextSearch {
        self.checked_read(|| {
            Ok(self
                .scan
                .search_text_until(&setups, &words, None, || !self.active()))
        })
        .unwrap_or_default()
    }

    /// Supplies the current volume table from the app layer. The `Scan` read method shared by all
    /// callers checks authorization.
    fn checked_read<T>(
        &self,
        read: impl FnOnce() -> Result<T, layerglass_core::Error>,
    ) -> Result<T, LayerglassError> {
        if !self.active() {
            return Err(LayerglassError::NotScanned);
        }
        let _scope = self.read_scope();
        if !self.active() {
            return Err(LayerglassError::NotScanned);
        }
        let value = read()?;
        if !self.active() {
            return Err(LayerglassError::NotScanned);
        }
        Ok(value)
    }
}
