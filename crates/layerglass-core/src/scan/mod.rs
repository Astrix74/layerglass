//! Calls each tool's reader in registration order and collects the configuration report and paths
//! to watch. The app uses `Scan` to get the report and look up files, sessions, and secrets by ID.

/// Runnable tools, project directories, and files to back up before editing.
mod agents;
/// Masks secrets in component names after rule evaluation.
mod component_names;
/// File system changes to registered configuration files.
#[cfg(target_os = "macos")]
mod config_events;
/// IDs for opening registered directory entries and large files.
mod directory;
/// Supplies the registry and app with verified evidence of clients and versions.
pub(crate) mod installations;
/// Existing rules, skills, and hooks in a scope.
mod known;
/// The full file view, including masked text and all its marks.
mod marks;
/// Opens a file by ID with masked text, marks, and syntax highlighting.
mod open;
/// The first screenful returned when a large file opens.
mod preview;
/// Access checks for temporary projects.
mod project_access;
/// Updates the snapshot's text for one registered file only if both declarations and dependencies
/// stay unchanged.
mod refresh;
/// Saved directory registrations and the configurations they match in this scan.
mod registered_folders;
/// Searches masked file text for words.
mod search;
/// Lists sessions saved by a setup.
mod sessions;
/// Scopes full-text searches and reuses name matches in two-stage searches.
mod text_query;

#[cfg(target_os = "macos")]
pub use config_events::ConfigurationEvents;
pub use directory::ResourceReference;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::fs::paths::Roots;
use crate::model::{FileState, Report, Tool, ToolHeading, ToolId, ToolInstallation};
use crate::reading::directory::DirectoryRegistry;
use crate::reading::{Builder, Collected, Defined, FileEntry, WatchPath, setups, watch};
use crate::sources::{PreviewAccess, text};
use crate::{Error, NoPreferences, Preferences, PreviewDirectory};

/// The results of one scan, including the report on screen and everything needed to open its files
/// later. The app interface keeps these results until the next scan.
pub struct Scan {
    roots: Roots,
    /// Read-only access to the preferences source. Older snapshots reuse this reader when rereading
    /// by ID.
    preferences: Arc<dyn Preferences>,
    /// The report for this scan. The app can retain it separately to compare with the next report.
    report: Arc<Report>,
    /// Maps file IDs to registered sources, including disk files and system preferences.
    files: HashMap<String, FileEntry>,
    /// Looks up objects registered in this snapshot by directory and file ID as the user expands
    /// the resource tree.
    directory: DirectoryRegistry,
    /// Lookup tables unaffected by content-only updates. Shared with the previous snapshot without
    /// retaining its report or text.
    index: Arc<Index>,
    /// Caches masked text for this report by actual search scope. Builds the cache on demand only
    /// within the selected scope. The next report gets its own cache.
    texts: search::Texts,
}

/// A read-only index tied to the read scope and the structure of declarations. A structural change
/// replaces the entire index.
struct Index {
    /// Tools verified in known directories during this scan and published with the source index.
    installations: Vec<ToolInstallation>,
    agent_paths: agents::AgentPaths,
    /// Volume boundaries at the time of the full scan. When mounts change, previous read access
    /// checks for other entry points no longer apply.
    volumes: Option<crate::fs::read_scope::Volumes>,
    /// Whether the scan relies on temporary access granted through the folder picker. Access is
    /// always rechecked for temporary scopes.
    preview: Option<PreviewAccess>,
    /// Looks up files available to all tools by path. Tool-specific files are looked up separately
    /// by setup and authorization ID.
    by_path: HashMap<PathBuf, String>,
    /// Maps a file to the item representing the file itself, excluding items defined inside it.
    /// Import marks point to that item.
    item_of_file: HashMap<String, String>,
    /// IDs of all items in the report. Marks can point only to items in the report.
    items: HashSet<String>,
    /// Tracks what each file defines so the full file view can mark the corresponding lines.
    defined: HashMap<String, Vec<Defined>>,
    /// Each setup's directory, indexed by setup ID.
    setup_homes: HashMap<String, PathBuf>,
    /// Paths the readers request to watch. Files already read are added separately.
    watch: Vec<WatchPath>,
}

/// Scans each tool's configuration with an empty system preferences source.
pub fn scan(roots: &Roots) -> Scan {
    scan_with_preferences(roots, Arc::new(NoPreferences))
}

/// Scans with an explicit preferences reader. The app supplies the system implementation and tests
/// supply an in-memory one. Source rereads use the same reader.
pub fn scan_with_preferences(roots: &Roots, preferences: Arc<dyn Preferences>) -> Scan {
    scan_with_preview(roots, preferences, None, |_| {})
}

/// Scans native configurations and projects, optionally including a directory temporarily
/// authorized through the system picker and a local volume check. Discovery writes nothing.
pub fn scan_with_preview(
    roots: &Roots,
    preferences: Arc<dyn Preferences>,
    preview: Option<&PreviewDirectory>,
    discovered: impl FnOnce(Vec<ToolHeading>),
) -> Scan {
    scan_for_clients(roots, preferences, preview, &HashMap::new(), discovered)
}

/// Accepts only installation IDs discovered in this scan. If a client is removed, falls back to the
/// current preferred client. Selection parameters can't introduce extra paths.
pub fn scan_for_clients(
    roots: &Roots,
    preferences: Arc<dyn Preferences>,
    preview: Option<&PreviewDirectory>,
    clients: &HashMap<ToolId, String>,
    discovered: impl FnOnce(Vec<ToolHeading>),
) -> Scan {
    scan_with_project_databases(roots, preferences, preview, clients, None, discovered)
}

/// Supplements each setup's projects from database copies when the app provides a way to make them.
/// Without a copy, uses only file records.
pub fn scan_with_project_databases(
    roots: &Roots,
    preferences: Arc<dyn Preferences>,
    preview: Option<&PreviewDirectory>,
    clients: &HashMap<ToolId, String>,
    cloner: Option<&dyn crate::SessionCloner>,
    discovered: impl FnOnce(Vec<ToolHeading>),
) -> Scan {
    // Retry a changed skill entry point only on the first pass. Further changes leave it
    // unverified. If the preview changes, retry without it, even after a skill retry. Publish
    // progress only once.
    let mut notify = Some(discovered);
    let mut active_preview = preview;
    loop {
        let first = notify.is_some();
        // Cache path lookups temporarily during tool discovery.
        let mut remembering = crate::fs::disk::Remembering::start();
        let mut b = Builder::new(roots, Arc::clone(&preferences));
        // Finish discovering all tools first. After the progress callback, reuse the same
        // directories and register sources in tool list order. Recheck the tool list during full
        // scans and when the app returns to the foreground. Don't watch the entire home folder to
        // discover directories that don't exist yet.
        let mut agent_paths = agents::AgentPaths::default();
        let mut installations = installations::discover(roots, &mut agent_paths);
        for (id, record) in ToolId::supported().zip(&mut installations) {
            if let Some(choice) = clients.get(&id)
                && let Some(n) = record
                    .clients
                    .iter()
                    .position(|client| &client.id == choice)
            {
                record.clients.swap(0, n);
                let client = &record.clients[0];
                record.channel = Some(client.channel.clone());
                record.version.clone_from(&client.version);
            }
        }
        let found: Vec<_> = crate::tools::registry()
            .zip(&installations)
            .map(|(adapter, evidence)| {
                let (mut heading, folders) = adapter.homes(roots, evidence);
                // An app bundle confirms installation. Each reader decides whether it provides the
                // version needed for rules.
                if evidence.installed {
                    heading.status = crate::model::ToolStatus::Installed;
                } else if cloner.is_some()
                    && !heading.status.available()
                    && adapter.has_project_database(roots)
                {
                    heading.status = crate::model::ToolStatus::ConfigurationOnly;
                }
                (heading, folders)
            })
            .collect();
        if let Some(callback) = notify.take() {
            callback(found.iter().map(|(heading, _)| heading.clone()).collect());
            // Files on disk can change during the callback. Clear the cache on return and recheck
            // paths when reading configuration.
            drop(remembering);
            remembering = crate::fs::disk::Remembering::start();
        }
        // The native callback can pause indefinitely. Validate the temporary directory only after
        // it returns. Don't reuse its identity on disk from before discovery.
        b.preview = active_preview.and_then(PreviewDirectory::current);
        let preview = active_preview.filter(|_| b.preview.is_some());
        if let Some(dir) = preview {
            b.watch_project(dir);
            if let Some(project) = &b.preview {
                installations::inspect_project(roots, project, &mut installations);
            }
        }
        let prepared: Vec<_> = crate::tools::registry()
            .zip(found)
            .zip(&mut installations)
            .map(|((adapter, (heading, folders)), evidence)| {
                let mut databases = crate::sessions::database::ProjectDatabases {
                    cloner,
                    restricted: &mut evidence.restricted,
                };
                let setups = folders
                    .into_iter()
                    .map(|folder| {
                        let records = if heading.status.available() {
                            adapter.records(&mut b, &folder, &mut databases)
                        } else {
                            Default::default()
                        };
                        for (path, record) in &records {
                            if record.used || record.trust == Some(true) {
                                b.remember_project(path);
                            }
                        }
                        crate::tools::ProjectSetup {
                            folder,
                            records,
                            projects: Default::default(),
                        }
                    })
                    .collect::<Vec<_>>();
                (adapter, heading, setups)
            })
            .collect();
        let projects = std::mem::take(&mut b.known_projects);
        agent_paths.register_projects(projects.keys().chain(&b.preview));
        let tools = prepared
            .into_iter()
            .zip(&mut installations)
            .map(|((adapter, heading, mut setups), evidence)| {
                if heading.status.available() && adapter.supports_projects() {
                    adapter.select_projects(&mut b, &mut setups, &projects);
                }
                agent_paths.register_projects(setups.iter().flat_map(|setup| setup.records.keys()));
                adapter.read(&mut b, heading, setups, preview, evidence)
            })
            .collect();
        // A manually registered directory can move away temporarily or gain another tool later.
        // Watch only the entry point and the names required by the two detection rules.
        for folder in &roots.added {
            b.watch_reference(folder);
            for names in crate::tools::registry()
                .map(|a| a.own_files())
                .filter(|n| !n.is_empty())
            {
                b.watch_names(folder.clone(), names);
            }
            let markers: Vec<_> = crate::tools::registry()
                .flat_map(|a| a.info().folder_markers.iter().copied())
                .map(|marker| {
                    if let Some((dir, _)) = marker.split_once('/') {
                        b.watch_named_file(folder.join(marker));
                        dir
                    } else {
                        marker
                    }
                })
                .collect();
            b.watch_names(folder.clone(), &markers);
        }
        // Shell files can change where tools keep their directories. Reread when these files change
        // too.
        for file in setups::shell_files(roots) {
            b.watch_file(file);
        }
        if preview.is_some_and(|dir| !dir.is_current()) {
            // The entry point changed while building the report. Discard the entire candidate
            // report and this scan's directory cache, then reread only projects registered by the
            // original tools.
            active_preview = None;
            continue;
        }
        if first && b.skill_changed {
            continue;
        }
        return finish(
            roots,
            b.finish(),
            tools,
            preview,
            installations,
            agent_paths,
        );
    }
}

/// Combines registered sources and tool results into a scan and builds the reference and watch
/// indexes.
fn finish(
    roots: &Roots,
    read: Collected,
    tools: Vec<Tool>,
    preview: Option<&PreviewDirectory>,
    installations: Vec<ToolInstallation>,
    agent_paths: agents::AgentPaths,
) -> Scan {
    let mut item_of_file = HashMap::new();
    let mut items = HashSet::new();
    let setups = || tools.iter().flat_map(|t| &t.setups);
    // Kinds on tool pages and project pages.
    let in_setups = setups().flat_map(|s| &s.kinds);
    let in_projects = setups().flat_map(|s| &s.projects).flat_map(|p| &p.kinds);
    let restated = setups().flat_map(|s| &s.projects).flat_map(|p| &p.restated);
    for item in in_setups
        .chain(in_projects)
        .flat_map(|k| &k.items)
        .chain(restated)
    {
        items.insert(item.id.clone());
        // Symbolic links and direct imports can share one instruction item. Each reference in the
        // original text still navigates using its own registered file ID.
        if let crate::model::Detail::Memory(memory) = &item.detail {
            for usage in &memory.uses {
                if let (Some(file), Some(target)) = (&usage.file, &usage.item) {
                    item_of_file
                        .entry(file.clone())
                        .or_insert_with(|| target.clone());
                }
            }
        }
        // An item without line numbers represents an entire file. Record only the first such item
        // per file.
        if item.lines.is_none() {
            item_of_file
                .entry(item.file.clone())
                .or_insert_with(|| item.id.clone());
        }
    }
    // Move the fields out of `read` one at a time. After this partial move, we no longer use it as
    // a whole. Sort the report's files by displayed path.
    let mut tools = tools;
    component_names::protect_component_labels(&mut tools, &read.mcp_labels);
    let mut files = read.files;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    // Build the reverse lookup from path to ID.
    let mut entries: Vec<_> = read
        .entries
        .iter()
        .filter(|(_, entry)| entry.source.registered_scope().is_none())
        .collect();
    entries.sort_by_key(|(id, entry)| (entry.source.reference_rank(), *id));
    let mut by_path = HashMap::new();
    for (path, id) in entries.into_iter().filter_map(|(id, entry)| {
        entry
            .source
            .disk_path()
            .map(|path| (path.to_path_buf(), id.clone()))
    }) {
        by_path.entry(path).or_insert(id);
    }
    Scan {
        roots: roots.clone(),
        preferences: read.preferences,
        report: Arc::new(Report {
            registered_folders: registered_folders::registered(roots, &tools, &read.setup_homes),
            tools,
            files,
            folder_links: read.folder_links,
        }),
        files: read.entries,
        directory: read.directory,
        index: Arc::new(Index {
            volumes: crate::fs::read_scope::current_volumes(),
            preview: preview.map(PreviewDirectory::access),
            installations,
            agent_paths,
            by_path,
            item_of_file,
            items,
            defined: read.defined,
            setup_homes: read.setup_homes,
            watch: read.watch,
        }),
        texts: search::Texts::default(),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scan/registration.rs"]
mod tests;

impl Scan {
    /// Returns the report for this scan as shown in the interface.
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// Retains the report so the app can compare changes after handing off the snapshot. The
    /// snapshot keeps ownership of the file ID table and search cache.
    pub fn shared_report(&self) -> Arc<Report> {
        Arc::clone(&self.report)
    }

    /// Returns the original saved path for a registration ID. The user can still remove a
    /// registration after the directory becomes invalid. Arbitrary paths from the interface aren't
    /// accepted.
    pub fn added_folder(&self, registration: &str) -> Option<&Path> {
        self.roots
            .added
            .iter()
            .find(|folder| registered_folders::id(folder) == registration)
            .map(PathBuf::as_path)
    }

    /// Finds the first setup in report order whose resolved directory matches `folder`. The app
    /// checks this when adding a folder to avoid duplicates. Several tools can share one directory.
    /// Claude Code comes first if it matches.
    pub fn setup_of_folder(&self, folder: &Path) -> Option<&str> {
        let place = setups::real(folder);
        // Don't iterate over `setup_homes` directly. `HashMap` order varies between runs, so the
        // choice of setup would be unpredictable.
        self.report
            .tools
            .iter()
            .flat_map(|tool| &tool.setups)
            .find(|setup| {
                self.index
                    .setup_homes
                    .get(&setup.id)
                    .is_some_and(|home| setups::real(home) == place)
            })
            .map(|setup| setup.id.as_str())
    }

    /// Returns the paths to watch for changes to anything read during this scan. The app interface
    /// resets its watches from this list after each scan.
    pub fn watch_paths(&self) -> Vec<WatchPath> {
        // Asynchronous watch registration may finish after viewing ends. An old snapshot must
        // neither resolve an invalid directory nor return paths whose access was revoked during
        // computation.
        if !self.access_current() {
            return Vec::new();
        }
        let mut paths = watch::watch_paths(
            &self.index.watch,
            self.files.values().filter_map(|entry| {
                let path = entry.source.disk_path()?;
                if matches!(
                    entry.source,
                    crate::sources::resource::Source::Disk {
                        policy: crate::sources::resource::ReadPolicy::Registered(..),
                        ..
                    }
                ) {
                    // Registration already verified the physical file. If a link replaces the
                    // directory, don't use an old ID to explore the new target.
                    let real = &entry.stamp.as_ref()?.real;
                    if crate::fs::paths::real_file(real).as_ref() != Some(real) {
                        return None;
                    }
                    return Some((real.as_path(), Some(real.as_path())));
                }
                Some((path, entry.stamp.as_ref().map(|stamp| stamp.real.as_path())))
            }),
        );
        // A registered path or import may link to an ancestor of the home folder. Only after
        // resolving all links can we check what the system will actually watch. The home folder
        // itself may be a link. Exclude ancestors of both its original and resolved paths from the
        // watch list.
        let real_home = crate::fs::paths::follow(&self.roots.home);
        paths.retain(|entry| {
            std::iter::once(&self.roots.home)
                .chain(real_home.as_ref())
                .all(|home| entry.path == *home || !home.starts_with(&entry.path))
        });
        if self.access_current() {
            paths
        } else {
            Vec::new()
        }
    }

    /// Rereads a masked value from the file at the user's request and retains nothing. `id` is the
    /// file ID, `index` is the secret's position starting at 0, and `seen` is the version the user
    /// is viewing. If the file has changed since then, refuses to reveal the value because the
    /// index may now refer to another line.
    pub fn reveal_secret(&self, id: &str, index: u32, seen: &str) -> Result<String, Error> {
        self.checked_read(id, || {
            let entry = self
                .files
                .get(id)
                .ok_or_else(|| Error::UnknownFile(id.to_owned()))?;
            let (read, _, secrets) =
                entry
                    .read_current(self.preferences.as_ref())
                    .ok_or_else(|| Error::FileChanged {
                        path: entry.source.display(&self.roots),
                    })?;
            if read.state != FileState::Text {
                return Err(Error::NotText {
                    path: entry.source.display(&self.roots),
                });
            }
            let text = text::shown(&read.text);
            // The versions differ, so the file has changed.
            if entry.revision != seen {
                return Err(Error::FileChanged {
                    path: entry.source.display(&self.roots),
                });
            }
            // Construct this error only when needed.
            let unknown = || Error::UnknownSecret {
                file: id.to_owned(),
                index,
            };
            let range = secrets
                .into_iter()
                .nth(index as usize)
                .ok_or_else(unknown)?;
            // Return the original value without logging or storing it.
            Ok(text[range].to_owned())
        })
    }
}
