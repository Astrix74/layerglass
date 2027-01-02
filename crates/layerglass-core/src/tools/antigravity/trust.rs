//! The directory where `agy` starts must be trusted first. Personal settings list trusted
//! directories in `trustedWorkspaces`. Without trust, the CLI stops at startup and loads nothing
//! from the project. See <https://antigravity.google/docs/settings/>.
use super::layers::Project;
use crate::fs::paths;
use crate::sources::{Discovery, json::Document};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Trusted directories.
#[derive(Default)]
pub(super) struct Trust {
    folders: Vec<PathBuf>,
}

impl Trust {
    /// Reads the list from personal settings.
    pub(super) fn new(scan: &Discovery<'_>, settings: Option<&Document>) -> Self {
        let list = settings
            .and_then(|doc| {
                doc.data
                    .get("trustedWorkspaces")
                    .filter(|list| super::schema::valid(&["trustedWorkspaces"], list, &doc.data))
            })
            .and_then(Value::as_array);
        let folders = list
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|dir| scan.roots.resolve(dir, Path::new("/")))
            .collect();
        Self { folders }
    }

    /// Whether the open directory or any of its ancestors is trusted.
    pub(super) fn covers(&self, project: &Project) -> bool {
        self.folders.iter().any(|dir| {
            project.current.starts_with(dir)
                || paths::real_dir(dir).is_some_and(|real| project.current.starts_with(real))
        })
    }
}
