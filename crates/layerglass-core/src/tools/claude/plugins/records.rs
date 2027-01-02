//! Plugin information from settings and Claude Code's records includes switches in
//! `enabledPlugins`, installation records in `installed_plugins.json`, and each marketplace's
//! location.
//!
//! The `read` function in `plugins/mod.rs` and the project page's `plugins/in_project.rs` use these
//! records to build a `Plugin`. The documentation covers only part of the installation record
//! format. The reader interprets the rest based on observations on this Mac.
//!
//! See <https://code.claude.com/docs/en/plugins/loading> ("Find where a plugin is enabled" and
//! "Find plugins on disk"), <https://code.claude.com/docs/en/plugins/install> ("Choose an install
//! scope"), and <https://code.claude.com/docs/en/managed-settings>.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::format::json::{self, Json, Node};
use crate::fs::paths;
use crate::model::{Lines, ReferenceProblem, Source, Use};
use crate::reading::{Builder, Opened};
use crate::tools::claude::settings::{self, Effective};

/// What settings files specify for a plugin. When no file mentions it, `Default` leaves all fields
/// empty.
#[derive(Default)]
pub(super) struct Switch {
    /// The effective switch. A value of `true` enables the plugin and `false` disables it. The
    /// value is `None` if no settings file mentions it.
    pub value: Option<bool>,
    pub forced: bool,
    /// Managed settings explicitly enable or disable the plugin.
    pub by_admin: bool,
    /// The file ID and lines of the effective value.
    pub at: Option<(String, Lines)>,
    /// Every setting that mentions the plugin, with the effective one first.
    pub uses: Vec<Use>,
}

/// Returns plugin switches from this scan's effective settings in a map sorted by plugin ID.
///
/// The `Effective` settings already resolve each member and its source using the per-plugin merge
/// rules for `enabledPlugins`. Keeps the effective value's file, line numbers, and managed flag
/// along with every declaration of the switch for the tool and project pages. See "Find where a
/// plugin is enabled" in plugins/loading and managed-settings.
pub(super) fn switches(effective: &Effective, b: &Builder) -> BTreeMap<String, Switch> {
    effective
        .get(&["enabledPlugins"])
        .into_iter()
        .flat_map(|value| &value.members)
        .filter_map(|member| {
            let value = member.value.boolean()?;
            let document = member.value.document;
            let read = b.open(document.file)?;
            let lines = read.json()?.lines_of(member.written);
            Some((
                member.written.name.clone(),
                Switch {
                    value: Some(value),
                    forced: document.source == Source::Managed && value,
                    by_admin: document.source == Source::Managed,
                    at: Some((document.file.to_owned(), lines)),
                    uses: settings::switch_uses(
                        effective,
                        "enabledPlugins",
                        &member.written.name,
                        b,
                    ),
                },
            ))
        })
        .collect()
}

/// The filename of a registered file without its directory, such as `settings.json`. Used in switch
/// descriptions.
pub(crate) fn file_name(b: &Builder, id: &str) -> String {
    b.key_of(id)
        .and_then(|k| {
            Path::new(&k)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_default()
}

/// One installation record in `installed_plugins.json`.
pub(super) struct Record {
    /// The installation path from `installPath`.
    pub path: PathBuf,
    pub version: Option<String>,
    /// The file ID and lines of this record.
    pub at: (String, Lines),
}

/// Installation records for a plugin. An installation for all projects takes precedence over one
/// for a single project, which applies only on that project's page (see "Choose an install scope"
/// in plugins/install). If settings enable the plugin for all projects but only project-specific
/// records exist, uses the first one.
#[derive(Default)]
pub(super) struct Installed {
    /// The first installation for all projects, with a `scope` other than `project` or `local`.
    pub every: Option<Record>,
    /// Project-specific installations paired with their recorded project directories. The
    /// undocumented `projectPath` field was observed on this Mac on 2026-11-04.
    pub per_project: Vec<(String, Record)>,
}

impl Installed {
    /// The tool page uses the installation for all projects or falls back to the first
    /// project-specific installation.
    pub(super) fn any(mut self) -> Option<Record> {
        // Calling `take` removes the value and leaves `None` in its place.
        self.every.take().or_else(|| {
            let mut rows = self.per_project.into_iter();
            rows.next().map(|(_, record)| record)
        })
    }

    /// The project page uses the installation for all projects or falls back to the installation
    /// for project `dir`.
    pub(super) fn for_project(self, dir: &Path) -> Option<Record> {
        let Self { every, per_project } = self;
        every.or_else(|| {
            per_project
                .into_iter()
                .find(|(path, _)| Path::new(path) == dir)
                .map(|(_, record)| record)
        })
    }
}

/// Reads the open `installed_plugins.json` file (`opened`). Under `plugins`, each plugin ID maps to
/// a group of installation records. Returns the map sorted by ID, or an empty map if the file is
/// missing or can't be read as JSON.
pub(super) fn installs(opened: Option<&Opened>) -> BTreeMap<String, Installed> {
    let mut out: BTreeMap<String, Installed> = BTreeMap::new();
    let Some(read) = opened.and_then(Opened::json) else {
        return out;
    };
    let Some(plugins) = read.node.get("plugins").and_then(Node::members) else {
        return out;
    };
    for m in json::last_members(plugins) {
        let Json::Array(rows) = &m.value.value else {
            continue;
        };
        let installed = out.entry(m.name.clone()).or_default();
        for row in rows {
            // Skip records without an installation path.
            let Some(path) = row.get("installPath").and_then(Node::as_str) else {
                continue;
            };
            let record = Record {
                path: PathBuf::from(path),
                version: row.get("version").and_then(Node::as_str).map(str::to_owned),
                at: (
                    read.file.to_owned(),
                    // The offset `end` is one byte past the record. Subtract one to reach its last
                    // line.
                    Lines {
                        from: read.line(row.start),
                        to: read.line(row.end.saturating_sub(1)),
                    },
                ),
            };
            // Records with `scope` set to `project` or `local` belong to a single project.
            let one_project = matches!(
                row.get("scope").and_then(Node::as_str),
                Some("project" | "local")
            );
            if one_project {
                let folder = row.get("projectPath").and_then(Node::as_str).unwrap_or("");
                installed.per_project.push((folder.to_owned(), record));
            } else {
                // Keep the first record. The `get_or_insert` call inserts only when the current
                // value is `None`.
                installed.every.get_or_insert(record);
            }
        }
    }
    out
}

/// Distinguishes missing installation records from unreadable ones. An unreadable record can't
/// establish that an enabled plugin is missing.
pub(super) fn install_index(home: &Path, b: &mut Builder) -> (BTreeMap<String, Installed>, bool) {
    let path = home.join("plugins/installed_plugins.json");
    let read = paths::reference_file(&path);
    let opened = read.as_ref().ok().and_then(|path| {
        let file = b.file(path);
        b.open(&file)
    });
    let known = matches!(read, Err((ReferenceProblem::Missing, _)))
        || opened.as_ref().and_then(Opened::json).is_some_and(|read| {
            read.node
                .get("plugins")
                .and_then(Node::members)
                .is_some_and(|entries| {
                    json::last_members(entries)
                        .iter()
                        .all(|entry| matches!(entry.value.value, Json::Array(_)))
                })
        });
    (installs(opened.as_ref()), known)
}

/// Finds each marketplace's `marketplace.json` and directory at the recorded location. The setup
/// directory is `home`. Maps marketplace names to the open `marketplace.json` file and directory.
/// Omits marketplaces with no recorded location or no `marketplace.json` there.
pub(super) fn marketplaces(home: &Path, b: &mut Builder) -> HashMap<String, (Opened, PathBuf)> {
    let mut out = HashMap::new();
    // The second file records marketplaces hosted on claude.ai (see "Find plugins on disk" in
    // plugins/loading). Assume it uses the same format as the first.
    for name in [
        "known_marketplaces.json",
        "known_marketplaces_claudeai.json",
    ] {
        let path = home.join("plugins").join(name);
        if paths::real_file(&path).is_none() {
            continue;
        }
        let id = b.file(&path);
        let Some(known) = b.open(&id) else {
            continue;
        };
        let Some(read) = known.json() else {
            continue;
        };
        let Some(list) = read.node.members() else {
            continue;
        };
        for m in json::last_members(list) {
            // The marketplace location in the record.
            let Some(place) = m.value.get("installLocation").and_then(Node::as_str) else {
                continue;
            };
            let place = PathBuf::from(place);
            let file = place.join(".claude-plugin/marketplace.json");
            if paths::real_file(&file).is_none() {
                continue;
            }
            let file = b.file(&file);
            if let Some(opened) = b.open(&file) {
                out.insert(m.name.clone(), (opened, place));
            }
        }
    }
    out
}
