//! Builds the sidebar project list from projects recorded by the setups on screen. If two tools
//! record the same folder, one row shows what each tool knows about it, including whether it was
//! used, when it was last used, and whether it's trusted.
//!
//! Existing directories with a record of use or explicit trust are available for inspection. The
//! list sorts by most recent use, then by directory name.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::shown_setup;
use crate::model::{ProjectRow, ProjectTool, Report, ShownSetup};

/// Returns the sorted projects recorded by the setups on screen, one row per folder. `shown`
/// identifies the current configuration selections. Tools with an installation, configuration, or
/// project record contribute existing directories that are in preview, have been used, or are
/// explicitly trusted.
pub fn project_rows(report: &Report, shown: &[ShownSetup]) -> Vec<ProjectRow> {
    let mut rows = unsorted_rows(report, shown, &|| false);
    rows.sort_by(order);
    rows
}

/// Applies the same inclusion rules to queries and the sidebar. Search needs only IDs, so it skips
/// sorting. Stops merging promptly when a query goes stale.
pub(crate) fn unsorted_rows(
    report: &Report,
    shown: &[ShownSetup],
    cancelled: &impl Fn() -> bool,
) -> Vec<ProjectRow> {
    let mut rows: Vec<ProjectRow> = Vec::new();
    let mut positions: HashMap<&str, usize> = HashMap::new();
    for tool in report
        .tools
        .iter()
        .filter(|tool| tool.has_project_context())
    {
        let Some(setup) = shown_setup(tool, shown) else {
            continue;
        };
        for project in setup.projects.iter().filter(|project| !project.gone) {
            if cancelled() {
                return Vec::new();
            }
            let fact = ProjectTool {
                tool: tool.id,
                setup: setup.id.clone(),
                used: project.used,
                last_used: project.last_used,
                trust: project.trust,
            };
            // If another tool already recorded this folder, merge it into that row.
            match positions.get(project.id.as_str()) {
                Some(&index) => {
                    rows[index].preview |= project.preview;
                    rows[index].tools.push(fact);
                }
                None => {
                    positions.insert(&project.id, rows.len());
                    rows.push(ProjectRow {
                        preview: project.preview,
                        id: project.id.clone(),
                        name: project.name.clone(),
                        path: project.path.clone(),
                        last_used: None,
                        tools: vec![fact],
                    });
                }
            }
        }
    }
    // Trust alone is enough to inspect a project's configuration. The user doesn't have to start a
    // session first.
    rows.retain(|row| {
        row.preview
            || row
                .tools
                .iter()
                .any(|tool| tool.used || tool.trust == Some(true))
    });
    for row in &mut rows {
        row.last_used = row.tools.iter().filter_map(|t| t.last_used).max();
    }
    rows
}

/// Orders rows by most recent use, with missing timestamps last. Breaks ties by name ignoring case,
/// then by path for a consistent order.
fn order(a: &ProjectRow, b: &ProjectRow) -> Ordering {
    // Put recently used projects first and those without a timestamp last.
    b.last_used
        .cmp(&a.last_used)
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        .then_with(|| a.path.cmp(&b.path))
}
