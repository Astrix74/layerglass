//! Checks whether Kimi already trusts the current project. For untrusted projects, Kimi skips
//! project MCP files and permission rules in `local.toml`. It uses all other content as usual.
//! <https://github.com/MoonshotAI/kimi-code/blob/5ee2c92e37516b7cb4dbc3315d1e6de9959caee2/packages/agent-core-v2/src/project/projectTrust/projectTrustStore.ts>
use super::configs::Configs;
use super::directories::register;
use crate::fs::disk;
use crate::model::declaration::{Category, Reason, Scope, State};
use crate::sources::{Discovery, ENTRY_LIMIT, Fact, text};
use serde_json::Value;
use std::path::Path;

/// The trust record directory. Each project has one file named from its path.
const RECORDS: &str = "workspace-trust";

/// A record contains only a path and a timestamp. Larger files can't be trust records.
const RECORD_BYTES: usize = 4096;

/// The current project's trust status.
#[derive(Clone, Copy)]
pub(super) enum Trust {
    /// Project content is available because a trust record exists or the settings disable trust
    /// checks.
    Granted,
    /// No trust record was found. The user can choose to trust the project when starting Kimi.
    Missing,
    /// The configuration or record is unreadable. Identifies the file in question.
    Unknown(Option<usize>),
}

impl Trust {
    /// The current state, reason and related file for a declaration that requires trust.
    pub(super) fn state(self) -> (State, Reason, Option<usize>) {
        match self {
            Self::Granted => (State::Selected, Reason::DeclaredHere, None),
            Self::Missing => (State::Unconfirmed, Reason::TrustRequired, None),
            Self::Unknown(file) => (State::Unconfirmed, Reason::IncompleteSource, file),
        }
    }

    /// Whether project content is already available for use.
    pub(super) fn granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

/// Looks up trust for the current project. `home` is Kimi's user directory. Registers only the
/// current project's record and omits other projects.
pub(super) fn find(scan: &mut Discovery<'_>, configs: &Configs, home: &Path) -> Trust {
    let required = configs.effective(&["workspace", "require_trust"]);
    if required.is_some_and(|(_, value)| value == &Value::Bool(false)) {
        return Trust::Granted;
    }
    let Some(project) = scan.project else {
        return Trust::Missing;
    };
    scan.layer(Scope::Personal, home.to_path_buf());
    let dir = home.join(RECORDS);
    let Ok(names) = disk::read_dir(&dir) else {
        // Kimi creates this directory the first time the user trusts a project.
        scan.catalog.watched.push(dir);
        return configs
            .unread
            .map_or(Trust::Missing, |file| Trust::Unknown(Some(file)));
    };
    scan.catalog.trees.push(dir.clone());
    let mut unread = configs.unread.map(Some);
    let mut names: Vec<_> = names.take(ENTRY_LIMIT).filter_map(Result::ok).collect();
    names.sort();
    for name in names {
        let Some(name) = name.to_str().filter(|name| !name.contains(".tmp.")) else {
            continue;
        };
        if scan.remaining == 0 {
            scan.catalog.incomplete = true;
            unread = unread.or(Some(None));
            break;
        }
        scan.remaining -= 1;
        let root = text::read_start(&dir.join(name), RECORD_BYTES)
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|record| record.get("root")?.as_str().map(str::to_owned));
        let Some(root) = root else {
            continue;
        };
        if scan.roots.resolve(&root, Path::new("/")) != project {
            continue;
        }
        let relative = format!("{RECORDS}/{name}");
        let Some(file) = register(scan, &relative, Category::Permissions) else {
            continue;
        };
        if scan.catalog.files[file].problem.is_some() {
            scan.incomplete_source(file);
            return Trust::Unknown(Some(file));
        }
        let fact = Fact::new(
            Category::Permissions,
            RECORDS,
            State::Selected,
            Reason::DeclaredHere,
            None,
        );
        scan.record(file, fact);
        return Trust::Granted;
    }
    unread.map_or(Trust::Missing, Trust::Unknown)
}
