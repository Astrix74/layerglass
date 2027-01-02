//! During a scan, each tool's reader gets file contents and parse results through `Builder`.
//! `Builder` records the files each kind uses, definitions in those files, and paths to watch so
//! the app can list sources, annotate the original text, and track changes.
//!
//! `registration.rs` handles file registration, `watching.rs` handles watches, and `definitions.rs`
//! handles definitions and diagnostics. Once all reads finish, `scan` calls [`Builder::finish`] to
//! take the [`Collected`] data and build a snapshot.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use super::directory::DirectoryRegistry;
use super::folder_links::FolderLinks;
use super::{Defined, FileEntry, Opened, WatchPath};
use crate::fs::paths::Roots;
use crate::model::{DiagnosticReason, FileMeta, FileRole, FileState, FolderLink, KindId};
use crate::sources::Loaded;
use crate::{PreferenceKey, Preferences};

/// Reuses files and display information already read during this scan, keyed by source ID.
pub(crate) struct Builder<'a> {
    pub(super) roots: &'a Roots,
    /// The preferences reader for this scan. The scan result retains it to reread sources.
    pub(super) preferences: Arc<dyn Preferences>,
    /// Preference keys confirmed absent in this scan, so different setups don't repeat the same
    /// lookup.
    pub(super) absent_preferences: HashSet<PreferenceKey>,
    /// Git indexes shared across this scan. Errors are cached too. Index contents stay in the
    /// reading layer.
    git_indexes: crate::sources::repo::TrackingCache,
    pub(super) metas: Vec<FileMeta>,
    /// Directories containing these files that are reached through symbolic links.
    pub(super) folder_links: FolderLinks,
    /// Maps file IDs to registered sources, including disk files and system preferences.
    pub(super) entries: HashMap<String, FileEntry>,
    /// Resource tree roots and paths expanded on demand, accessible only through IDs from this
    /// snapshot.
    pub(crate) directory: DirectoryRegistry,
    /// Skill, plugin, and memory directories already enumerated in this scan, keyed by resource
    /// root ID. Projects that use the same directory share the result.
    pub(super) previews: HashMap<String, crate::model::Folder>,
    /// Skill and plugin directories read only when the user expands them, keyed by entry file ID
    /// and directory. Each project registers personal items again.
    pub(super) deferred: HashMap<(String, PathBuf), crate::model::Folder>,
    /// Files and directories already checked by tools that register sources by rule file. Projects
    /// share these results.
    pub(crate) observed: crate::sources::Observed,
    /// Maps file IDs to the definitions each kind lists from that file.
    pub(super) defined: HashMap<String, Vec<Defined>>,
    /// Setup directories keyed by setup ID.
    pub(crate) setup_homes: HashMap<String, PathBuf>,
    /// MCP display names substituted by item ID after native rules run, so masking can't affect
    /// name matching or approval decisions.
    pub(super) mcp_labels: HashMap<String, String>,
    pub(crate) config_dir: PathBuf,
    /// Discovery and content registration saw different objects at the skill entry point. The first
    /// conflict discards the entire scan.
    pub(crate) skill_changed: bool,
    /// The project directory being read, used to resolve paths relative to the project.
    pub(crate) project_dir: Option<PathBuf>,
    /// The system picker's selection for this session only. It stays out of the native trust table
    /// and the setup directory registry.
    pub(crate) preview: Option<PathBuf>,
    /// Projects deduplicated by the paths the tools recorded. The values are real directories that
    /// limit the scope of file reads.
    pub(crate) known_projects: BTreeMap<PathBuf, PathBuf>,
    pub(super) watch: Vec<WatchPath>,
    /// Text file contents by file ID. Sharing through `Rc` lets readers retain the contents without
    /// keeping `Builder` borrowed.
    pub(super) loaded: HashMap<String, Rc<Loaded>>,
    /// The five declarative adapters share one limit on extra content prefetched per scan.
    /// Projects, personal setups, and different tools can't each claim a separate allowance.
    pub(crate) preview_bytes_left: u64,
    /// The kind being read. Subsequent file requests are recorded under it.
    pub(super) reading: Option<KindId>,
    /// Whether the requested file is on disk but has no effect here.
    pub(super) idle: bool,
    /// Every file requested by each kind, in request order, including duplicates.
    pub(super) touched: Vec<Touched>,
}

/// Everything registered during one scan.
pub(crate) struct Collected {
    /// The preferences reader for this scan. The snapshot uses it to reread system preferences.
    pub preferences: Arc<dyn Preferences>,
    pub files: Vec<FileMeta>,
    /// Directories containing these files that are reached through symbolic links.
    pub folder_links: Vec<FolderLink>,
    /// The source and revision for each file ID.
    pub entries: HashMap<String, FileEntry>,
    /// Resource directories that can be expanded by ID.
    pub directory: DirectoryRegistry,
    pub defined: HashMap<String, Vec<Defined>>,
    /// Setup directories keyed by setup ID.
    pub setup_homes: HashMap<String, PathBuf>,
    /// Masked MCP names to substitute in the report, keyed by item ID.
    pub mcp_labels: HashMap<String, String>,
    pub watch: Vec<WatchPath>,
}

/// A file a kind requested, even if another kind registered it first. "Source files" uses these
/// requests to determine each file's kinds.
pub(crate) struct Touched {
    pub file: String,
    /// The kind that requested the file, or `None` if no kind has started reading yet.
    pub kind: Option<KindId>,
    /// Whether the file was marked inactive when requested.
    pub idle: bool,
}

impl<'a> Builder<'a> {
    /// Creates an empty `Builder` for a full scan or a single-file refresh.
    pub(crate) fn new(roots: &'a Roots, preferences: Arc<dyn Preferences>) -> Self {
        Self {
            roots,
            preferences,
            absent_preferences: HashSet::new(),
            git_indexes: crate::sources::repo::TrackingCache::default(),
            metas: Vec::new(),
            folder_links: Default::default(),
            entries: HashMap::new(),
            defined: HashMap::new(),
            setup_homes: HashMap::new(),
            mcp_labels: HashMap::new(),

            config_dir: PathBuf::new(),
            directory: Default::default(),
            previews: HashMap::new(),
            deferred: HashMap::new(),
            observed: Default::default(),
            skill_changed: false,

            project_dir: None,
            preview: None,
            known_projects: BTreeMap::new(),
            watch: Vec::new(),
            loaded: HashMap::new(),
            preview_bytes_left: crate::fs::read_scope::MAX_FILE_BYTES,
            reading: None,
            idle: false,
            touched: Vec::new(),
        }
    }

    /// Checks whether Git tracks a local settings file. Watches only metadata that affects the
    /// decision and keeps Git files out of the report.
    pub(crate) fn tracked(&mut self, path: &Path) -> Result<bool, crate::model::LocalTrustIssue> {
        let (tracked, watched) = self.git_indexes.check(self.roots, path);
        for file in watched {
            if let Some(parent) = file.parent() {
                let names: &[&str] = match file.file_name().and_then(|name| name.to_str()) {
                    Some(".git") => &[".git"],
                    Some("index" | "config" | "commondir") => &["index", "config", "commondir"],
                    Some(name) if name.starts_with("sharedindex.") => &["sharedindex.*"],
                    _ => &[],
                };
                if !names.is_empty() {
                    self.watch_names(parent.to_path_buf(), names);
                }
            }
            self.watch_file(file);
        }
        tracked
    }

    /// Returns the registered data once all tool reads finish. First extends credential protection
    /// to every other entry point for the same file, so the order in which tools and projects
    /// register files doesn't matter.
    pub(crate) fn finish(mut self) -> Collected {
        self.protect_credential_aliases();
        Collected {
            preferences: self.preferences,
            files: self.metas,
            folder_links: self.folder_links.into_list(),
            entries: self.entries,
            directory: self.directory,
            defined: self.defined,
            setup_homes: self.setup_homes,
            mcp_labels: self.mcp_labels,
            watch: self.watch,
        }
    }

    /// Records a local directory that has been used or trusted. The picker grants separate access
    /// to directories opened for a temporary preview.
    pub(crate) fn remember_project(&mut self, dir: &Path) {
        if dir.is_absolute()
            && let Some(real) = crate::fs::paths::real_dir(dir)
            && self.preview.as_ref() != Some(&real)
            && let Some(home) = crate::fs::paths::real_dir(&self.roots.home)
            && !crate::sources::home_or_ancestor(&home, &real)
        {
            self.known_projects.insert(dir.to_path_buf(), real);
        }
    }

    /// Returns the roots for this scan. The returned `&'a Roots` borrows `Roots` itself, leaving
    /// `Builder` free to change while the reference is held.
    pub(crate) fn roots(&self) -> &'a Roots {
        self.roots
    }

    /// Uses the path text itself as the key. File and item IDs derive from this key, so they stay
    /// stable while the path stays the same.
    pub(crate) fn key(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    /// Assigns subsequent file requests to this kind. Readers call it before reading a kind.
    pub(crate) fn reading(&mut self, kind: KindId) {
        self.reading = Some(kind);
    }

    /// Leaves subsequent file requests without a kind. These files, such as a project's
    /// `.worktreeinclude`, appear only under "Source files".
    pub(crate) fn reading_no_kind(&mut self) {
        self.reading = None;
    }

    /// Marks subsequent file requests as present on disk but inactive (`true`), as with skills
    /// synced from another account, or active again (`false`).
    pub(crate) fn idle(&mut self, idle: bool) {
        self.idle = idle;
    }

    /// Returns the files accessed since the last call and clears the record.
    pub(crate) fn take_touched(&mut self) -> Vec<Touched> {
        std::mem::take(&mut self.touched)
    }

    /// Marks a registered file's role, such as personal settings or global configuration. The role
    /// determines line descriptions throughout the file and the settings label on its card.
    pub(crate) fn set_role(&mut self, id: &str, role: FileRole) {
        if let Some(meta) = self.metas.iter_mut().find(|m| m.id == id) {
            meta.role = Some(role);
        }
        if let Some(entry) = self.entries.get_mut(id) {
            entry.role = Some(role);
        }
        if matches!(
            role,
            FileRole::UserSettings
                | FileRole::ProjectSettings
                | FileRole::LocalSettings
                | FileRole::ManagedSettings
                | FileRole::GlobalConfig
                | FileRole::Keybindings
        ) && let Some(opened) = self.open(id)
            && let Some(read) = opened.json()
            && read.node.members().is_none()
        {
            self.definition_issue(
                &read,
                &[],
                read.node,
                KindId::Settings,
                DiagnosticReason::Structure {
                    expected: crate::model::DefinitionShape::Object,
                },
            );
        }
    }

    /// Marks a registered file as used by a command that generates credentials. Its text stays out
    /// of search (`FileEntry::credential`).
    pub(crate) fn set_credential(&mut self, id: &str) {
        if let Some(entry) = self.entries.get_mut(id) {
            entry.credential = true;
            entry.preview = None;
        }
    }

    /// Lets users explicitly open files that generate credentials. Keeps their contents out of the
    /// index and initial display cache even if links or other declarations also reference them.
    fn protect_credential_aliases(&mut self) {
        let protected: std::collections::HashSet<_> = self
            .entries
            .values()
            .filter(|entry| entry.credential)
            .filter_map(|entry| entry.stamp.as_ref().map(|stamp| stamp.identity()))
            .collect();
        if protected.is_empty() {
            return;
        }
        for entry in self.entries.values_mut() {
            if entry
                .stamp
                .as_ref()
                .is_some_and(|stamp| protected.contains(&stamp.identity()))
            {
                entry.credential = true;
                entry.preview = None;
            }
        }
    }

    /// Checks whether credential path rules block opening an ordinary reference. Separately
    /// registered native login files use `PrivateText`.
    pub(crate) fn is_sensitive(&self, id: &str) -> bool {
        self.file_state(id) == Some(FileState::Sensitive)
    }

    /// Returns the text status of a target already read. Required references use it to distinguish
    /// the file's presence from whether its contents could be read this time.
    pub(crate) fn file_state(&self, id: &str) -> Option<FileState> {
        self.entries.get(id).map(|entry| entry.state)
    }

    /// Returns true if the reader can't list the contents of a configuration it found. The
    /// interface uses the reason to distinguish errors from restrictions.
    pub(crate) fn is_broken(&self, id: &str) -> bool {
        self.metas.iter().any(|m| {
            m.id == id
                && (m.error.is_some()
                    || !matches!(
                        m.state,
                        FileState::Text | FileState::Sensitive | FileState::PrivateText
                    )
                    || m.definition_issues
                        .iter()
                        .any(|entry| entry.kind == KindId::Settings))
        })
    }

    /// Returns the path key used to derive item IDs for a registered file, or `None` if the file
    /// isn't registered.
    pub(crate) fn key_of(&self, id: &str) -> Option<String> {
        self.entries.get(id).map(|entry| entry.source.key())
    }

    /// Looks up the string an item points to in this scan's parse tree for use by the rules.
    /// Returns the original text without display masking.
    pub(crate) fn written_string(&self, file: &str, item: &str) -> Option<&str> {
        let definition = self
            .defined
            .get(file)?
            .iter()
            .find(|definition| definition.item.as_deref() == Some(item))?;
        self.loaded(file)?.node()?.at(&definition.path)?.as_str()
    }

    /// Returns a registered file's original contents only if it's a text file.
    pub(crate) fn text(&self, id: &str) -> Option<&str> {
        self.loaded.get(id).map(|l| l.text())
    }

    /// Returns a registered file's text and parse result.
    pub(crate) fn loaded(&self, id: &str) -> Option<&Loaded> {
        self.loaded.get(id).map(Rc::as_ref)
    }

    /// Opens a registered text file so a reader can examine it while registering other files (see
    /// [`Opened`]). Returns `None` for unregistered or nontext files.
    pub(crate) fn open(&self, id: &str) -> Option<Opened> {
        Some(Opened {
            file: id.to_owned(),
            key: self.key_of(id)?,
            loaded: Rc::clone(self.loaded.get(id)?),
        })
    }

    /// Registers a name the reader masked based on its structure. Two native keys may share a
    /// display name, so substitution waits until after the merge.
    pub(crate) fn register_mcp_label(&mut self, id: &str, original: &str, shown: String) {
        if original != shown {
            self.mcp_labels.insert(id.to_owned(), shown);
        }
    }
}
