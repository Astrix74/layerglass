//! Maps projects and tools from the core to the window's current scope. IDs can be matched across
//! refreshes. Drop-down positions are valid only for one version of the list.
use layerglass_core::{
    NoPreferences, PreviewDirectory, Roots, Scan,
    model::{ProjectRow, Report, ToolId},
    scan_with_preview,
};
use std::{path::PathBuf, sync::Arc};

/// Records the selection before refresh. Distinguishes no scope selection from an explicit choice
/// of This PC.
pub enum Scope {
    /// The initial view or an explicit selection of This PC.
    Home,
    /// Uses the project ID to find the project again in the next list.
    Project(String),
}

impl Scope {
    /// The first item in the native drop-down is This PC. The rest correspond to projects in the
    /// snapshot. Leaving the selection empty doesn't grant access to This PC.
    pub fn selected(rows: &[ProjectRow], index: Option<usize>) -> Option<Self> {
        match index? {
            0 => Some(Self::Home),
            n => rows.get(n - 1).map(|row| Self::Project(row.id.clone())),
        }
    }

    /// Clears the selection when the project becomes unavailable and waits for the user to choose a
    /// new scope explicitly.
    pub fn index(&self, rows: &[ProjectRow]) -> Option<usize> {
        match self {
            Self::Home => Some(0),
            Self::Project(id) => rows.iter().position(|row| &row.id == id).map(|i| i + 1),
        }
    }
}

/// Keeps only the tool IDs needed by the drop-down. Indices are valid only for the current list and
/// can't carry over from another scope.
#[derive(Default)]
pub struct ScopeTools {
    /// Tool IDs in the order of the current drop-down.
    pub choices: Vec<ToolId>,
    /// The current selection's position in this list. Stays unset when there's no usable default.
    pub selected: Option<usize>,
}

/// This PC lets users choose to inspect tools that aren't installed. Projects use only records the
/// core has filtered by the current configuration, project identity, and availability.
impl ScopeTools {
    /// Preserves the user's preference by ID when the selection changes. If the tool becomes
    /// unavailable, chooses a replacement only within the current scope.
    pub fn for_scope(
        report: &Report,
        project: Option<&ProjectRow>,
        preferred: Option<ToolId>,
    ) -> Self {
        let (choices, default): (Vec<_>, _) = if let Some(row) = project {
            (
                row.tools.iter().map(|item| item.tool).collect(),
                row.tools.first().map(|item| item.tool),
            )
        } else {
            (
                report
                    .tools
                    .iter()
                    .filter(|tool| tool.status != layerglass_core::model::ToolStatus::ProjectOnly)
                    .map(|tool| tool.id)
                    .collect(),
                report
                    .tools
                    .iter()
                    .find(|tool| tool.available())
                    .or_else(|| report.tools.first())
                    .map(|tool| tool.id),
            )
        };
        let position = |id| choices.iter().position(|item| *item == id);
        let selected = preferred
            .and_then(position)
            .or_else(|| default.and_then(position));
        Self { choices, selected }
    }

    /// Reads the selection from the current control. A cleared or out-of-bounds selection never
    /// falls back to a global tool.
    pub fn tool(&self, index: Option<usize>) -> Option<ToolId> {
        self.choices.get(index?).copied()
    }
}

/// The background thread checks the chosen folder and scans for changes. The window receives only
/// snapshots and access grants that can be published together.
pub struct PreviewChange {
    /// If a replacement fails, keep the current snapshot unless the previous access grant is
    /// invalid.
    pub snapshot: Option<ScopeSnapshot>,
    /// The user needs a warning because the new selection failed or the original directory is no
    /// longer available.
    pub unavailable: bool,
}

/// A temporary project delivered with the scan results. A regular refresh lets the user stay on the
/// page they're reading.
pub struct ScopeSnapshot {
    /// The configuration and readable scope for this scan.
    pub scan: Scan,
    /// The window's only temporary access grant.
    pub preview: Option<PreviewDirectory>,
    /// Navigates only after an explicit selection succeeds.
    pub focus: Option<String>,
}

/// Replaces the original selection only after the new access grant passes the core's checks. If the
/// old grant is no longer valid, removes its content even when the new selection fails.
pub fn load_scope(
    roots: &Roots,
    selected: Option<PathBuf>,
    previous: Option<PreviewDirectory>,
) -> PreviewChange {
    let choosing = selected.is_some();
    let candidate = match selected {
        Some(path) => PreviewDirectory::open(&path, roots),
        None => previous.clone().filter(PreviewDirectory::is_current),
    };
    let read = |directory: Option<&PreviewDirectory>| {
        scan_with_preview(roots, Arc::new(NoPreferences), directory, |_| {})
    };
    if let Some(directory) = candidate {
        let scan = read(Some(&directory));
        if scan.can_present_preview(&directory) {
            return PreviewChange {
                snapshot: Some(ScopeSnapshot {
                    scan,
                    focus: choosing.then(|| directory.id()),
                    preview: Some(directory),
                }),
                unavailable: false,
            };
        }
    }
    if choosing && previous.as_ref().is_none_or(PreviewDirectory::is_current) {
        return PreviewChange {
            snapshot: None,
            unavailable: true,
        };
    }
    // Start with a clean snapshot on the first read or after access is revoked. Never retain
    // sources that refer to the old grant.
    PreviewChange {
        snapshot: Some(ScopeSnapshot {
            scan: read(None),
            preview: None,
            focus: None,
        }),
        unavailable: choosing || previous.is_some(),
    }
}
