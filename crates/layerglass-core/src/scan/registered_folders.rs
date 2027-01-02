//! Maps saved directory registrations to the configurations discovered in this scan. Keeps
//! registrations by original path so users can still remove a registration if its directory becomes
//! invalid.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::fs::paths::Roots;
use crate::model::{RegisteredFolder, Tool};
use crate::{model::ids, reading::setups};

/// Computes a stable registration ID for a saved path without reading the disk. A broken symbolic
/// link or a change of target still leads to the same registration.
pub(super) fn id(folder: &Path) -> String {
    ids::id('d', &[&folder.to_string_lossy()])
}

/// Lists each registration and its matching configuration in the current report. Duplicate saved
/// paths appear once and are removed together.
pub(super) fn registered(
    roots: &Roots,
    tools: &[Tool],
    homes: &HashMap<String, PathBuf>,
) -> Vec<RegisteredFolder> {
    let mut seen = HashSet::new();
    roots
        .added
        .iter()
        .filter(|folder| seen.insert(folder.as_path()))
        .map(|folder| {
            let place = setups::real(folder);
            let setups = tools
                .iter()
                .flat_map(|tool| &tool.setups)
                .filter(|setup| {
                    homes
                        .get(&setup.id)
                        .is_some_and(|home| setups::real(home) == place)
                })
                .map(|setup| setup.id.clone())
                .collect();
            RegisteredFolder {
                id: id(folder),
                path: roots.display(folder),
                setups,
            }
        })
        .collect()
}
