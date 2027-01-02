//! Tracks what each item uses, including imports and links in instruction files, selections made by
//! settings, and settings that enable or disable skills and plugins. Also tracks what uses each
//! item and file on the page. These relationships supply the detail pane's lists of references and
//! its "Used by" section. The reader already records each instruction file's import depth in
//! `Memory.depth`.

use std::collections::HashSet;

use super::scope::{Scope, scopes};
use crate::model::{Report, ShownSetup, UseHow, UseState, UsedBy};

/// Returns what uses each item and file on the current page. `shown` identifies the displayed setup
/// for each tool. On a project page, `project` selects the merged items, including inactive ones.
/// On a tool page it's `None`. Counts only resolved uses. Records each use against
/// the target item if it exists, otherwise against the file. Counts repeated uses of the same
/// target by the same item in the same way only once.
pub fn used_by(report: &Report, shown: &[ShownSetup], project: Option<&str>) -> Vec<UsedBy> {
    in_scope(&scopes(report, shown, project))
}

/// Visits only sources in the selected scope.
pub(super) fn in_scope(views: &[Scope<'_>]) -> Vec<UsedBy> {
    let mut out: Vec<UsedBy> = Vec::new();
    // Track the target, the item using it, and how it uses it to avoid duplicates.
    let mut seen: HashSet<(String, String, UseHow)> = HashSet::new();
    for view in views {
        let kinds = &view.kinds;
        for item in kinds.iter().flat_map(|kind| &kind.items) {
            for used in item.uses() {
                if used.state != UseState::Found {
                    continue;
                }
                let Some(target) = used.item.as_ref().or(used.file.as_ref()) else {
                    continue;
                };
                if seen.insert((target.clone(), item.id.clone(), used.how)) {
                    out.push(UsedBy {
                        target: target.clone(),
                        by: item.id.clone(),
                        how: used.how,
                    });
                }
            }
        }
    }
    out
}
