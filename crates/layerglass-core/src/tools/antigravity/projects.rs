//! The trust list in personal settings identifies project locations but doesn't prove the projects
//! were used. See <https://antigravity.google/docs/settings/>.
use crate::{
    reading::Builder,
    tools::{ProjectRecord, Records, project_file},
};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Validates the trust list separately from other personal settings.
#[derive(Deserialize)]
struct Settings {
    #[serde(rename = "trustedWorkspaces")]
    folders: Vec<PathBuf>,
}

/// Takes only explicitly listed directories. The project reader determines how subdirectories
/// inherit trust.
pub(super) fn records(b: &mut Builder, home: &Path) -> Records {
    b.watch_entry(&home.join("settings.json"));
    let Some(settings) = project_file::<Settings>(home, "settings.json") else {
        return Records::new();
    };
    settings
        .folders
        .into_iter()
        .map(|path| {
            (
                path,
                ProjectRecord {
                    trust: Some(true),
                    ..Default::default()
                },
            )
        })
        .collect()
}
