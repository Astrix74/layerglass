//! Pins a scan and its report. Swift keeps both the snapshot and the report. Project pages, the
//! sidebar, search, and file queries all use this snapshot. Ongoing queries keep using the original
//! scan when a background refresh installs a new one. Opening a file still rereads its contents.
//! `FileView` identifies the version.

use std::fmt;
use std::sync::Arc;

use layerglass_core::Scan;
use layerglass_core::model::{Project, Report, Setup, Tool};

use crate::MountedVolumes;

/// The query interface for one scan. Holds the scan until all callers release it. Background
/// refreshes can't replace its report or ID table.
#[derive(uniffi::Object)]
pub struct Snapshot {
    /// The app's own directory for cloning session databases.
    pub(crate) data_folder: std::path::PathBuf,
    /// The window's access ID when the snapshot was delivered. Switching clients or removing a
    /// folder changes the ID, so the snapshot stops accepting content and search requests.
    pub(crate) generation: u64,
    /// The owning window's current access ID.
    pub(crate) access: Arc<std::sync::atomic::AtomicU64>,
    /// Explicit deactivation revokes all regular snapshots from this generation at once. Releasing
    /// the creator alone leaves authorized queries in progress unaffected.
    pub(crate) retired: Arc<std::sync::atomic::AtomicBool>,
    /// The scan pinned by this snapshot, including its report, file ID table, and search cache with
    /// secrets masked.
    pub(crate) scan: Arc<Scan>,
    /// The native mount table reader shared with the core. Even old snapshots fetch the complete
    /// current table when opening a file.
    pub(crate) volumes: Arc<dyn MountedVolumes>,
}

impl Snapshot {
    /// Disallows queries on old snapshots once the configuration is deactivated or the temporary
    /// project becomes invalid.
    pub(crate) fn active(&self) -> bool {
        self.access.load(std::sync::atomic::Ordering::Acquire) == self.generation
            && !self.retired.load(std::sync::atomic::Ordering::Acquire)
            && self.scan.access_active()
    }
}

impl Snapshot {
    /// Returns the complete report with all project contents. Rust tests use it to check scan
    /// results. Windows use `window_report`.
    pub fn report(&self) -> Report {
        self.scan.report().clone()
    }
}

#[uniffi::export]
impl Snapshot {
    /// Returns the report the window keeps, including local configuration, file metadata, and the
    /// project index. `project_view` computes project contents once for the selected ID. The
    /// snapshot stops returning reports if the window is deactivated, the client changes, a folder
    /// is removed, or access to the temporary project is revoked.
    pub fn window_report(&self) -> Option<Report> {
        if !self.active() {
            return None;
        }
        let report = self.scan.report();
        Some(Report {
            registered_folders: report.registered_folders.clone(),
            files: report.files.clone(),
            folder_links: report.folder_links.clone(),
            tools: report
                .tools
                .iter()
                .map(|tool| Tool {
                    id: tool.id,
                    status: tool.status,
                    version: tool.version.clone(),
                    setups: tool
                        .setups
                        .iter()
                        .map(|setup| Setup {
                            id: setup.id.clone(),
                            home: setup.home.clone(),
                            global: setup.global.clone(),
                            how: setup.how.clone(),
                            provider: setup.provider.clone(),
                            provider_issue: setup.provider_issue,
                            login: setup.login.clone(),
                            files: setup.files.clone(),
                            kinds: setup.kinds.clone(),
                            projects: setup.projects.iter().map(project_index).collect(),
                        })
                        .collect(),
                })
                .collect(),
        })
    }
}

impl fmt::Debug for Snapshot {
    /// Identifies the snapshot in debug output without exposing file contents or the search cache.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Snapshot").finish_non_exhaustive()
    }
}

/// Keeps the facts needed for navigation and invalidation checks without copying declaration trees,
/// merged values, or plugin sources across projects.
fn project_index(project: &Project) -> Project {
    Project {
        id: project.id.clone(),
        name: project.name.clone(),
        path: project.path.clone(),
        preview: project.preview,
        gone: project.gone,
        used: project.used,
        trust: project.trust,
        last_used: project.last_used,
        kinds: Vec::new(),
        files: Vec::new(),
        plugin_switches: Vec::new(),
        inherited: Vec::new(),
        without_items: Vec::new(),
        restated: Vec::new(),
        settings: None,
    }
}
