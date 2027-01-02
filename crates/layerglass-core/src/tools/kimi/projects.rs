//! Kimi Code saves projects in the user directory. If the new file is missing, it uses legacy
//! workspaces.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/app/project/fileProjectPersistence.ts#L140-L166>
use crate::{
    fs::{disk, paths},
    reading::Builder,
    tools::{ProjectRecord, Records, project_file},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A project registry and the IDs of deleted projects.
#[derive(Deserialize)]
struct Registry {
    projects: BTreeMap<String, Entry>,
    #[serde(default)]
    deleted_project_ids: HashSet<String>,
}

/// Legacy files use workspace IDs for the same records.
#[derive(Deserialize)]
struct Workspaces {
    workspaces: BTreeMap<String, Entry>,
    #[serde(default)]
    deleted_workspace_ids: HashSet<String>,
}

/// The directory and time saved when a project opens.
#[derive(Deserialize)]
struct Entry {
    root: PathBuf,
    last_opened_at: Option<String>,
    kind: Option<String>,
    #[serde(default)]
    additional_dirs: Vec<String>,
}

/// Checks the old file only if the new one is definitely missing. Corrupt records must never bring
/// deleted projects back.
fn load(b: &mut Builder, home: &Path) -> Option<Registry> {
    let path = home.join("projects.json");
    b.watch_entry(&path);
    if !paths::missing(&path) || disk::is_link(&path) {
        return project_file(home, "projects.json");
    }
    b.watch_entry(&home.join("workspaces.json"));
    let old: Workspaces = project_file(home, "workspaces.json")?;
    Some(Registry {
        projects: old.workspaces,
        deleted_project_ids: old.deleted_workspace_ids,
    })
}

/// Uses the most recent opening time when several IDs refer to the same directory.
pub(super) fn records(b: &mut Builder, home: &Path) -> Records {
    let mut records = Records::new();
    let Some(registry) = load(b, home) else {
        return records;
    };
    for (id, entry) in registry.projects {
        if registry.deleted_project_ids.contains(&id) {
            continue;
        }
        // Kimi writes ISO timestamps. The plist date reader parses RFC 3339 and supports fractional
        // seconds.
        let last_used = entry
            .last_opened_at
            .as_deref()
            .and_then(|s| plist::Date::from_xml_format(s).ok())
            .and_then(|date| SystemTime::from(date).duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let record = records.entry(entry.root).or_default();
        if !record.used || record.last_used < last_used {
            *record = ProjectRecord {
                used: true,
                last_used,
                managed: entry.kind.as_deref() == Some("managed"),
                additional_dirs: entry.additional_dirs,
                ..Default::default()
            };
        }
    }
    records
}
