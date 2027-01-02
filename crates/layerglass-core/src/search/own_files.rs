//! Identifies the user's own files across setups. `Scan` searches these files first, and `rank.rs`
//! gives their lines a score bonus.

use std::collections::HashSet;

use crate::model::Setup;

/// Returns the user's own files across setups, including project files. These files contain items
/// that didn't come from plugins. Searches prioritize these files because plugins supply many files
/// and matching lines are capped. Their lines also receive a score bonus.
pub(crate) fn own_files<'s>(
    setups: impl IntoIterator<Item = &'s Setup>,
    visible: Option<&HashSet<String>>,
    cancelled: &impl Fn() -> bool,
) -> HashSet<&'s str> {
    setups
        .into_iter()
        .flat_map(|setup| {
            let in_projects = setup
                .projects
                .iter()
                .take_while(|_| !cancelled())
                .filter(|project| visible.is_none_or(|ids| ids.contains(&project.id)))
                .flat_map(|project| &project.kinds);
            setup.kinds.iter().chain(in_projects)
        })
        .flat_map(|kind| &kind.items)
        .take_while(|_| !cancelled())
        .filter(|item| item.plugin.is_none())
        .map(|item| item.file.as_str())
        .collect()
}
