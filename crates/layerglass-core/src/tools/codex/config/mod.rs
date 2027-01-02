//! Codex configuration files include `config.toml`, its profile files, and machine configuration
//! and requirements. Each key gets one row under its catalog group. Tables of named items such as
//! `mcp_servers` and `plugins` each get a single row because their contents have their own tabs.
//!
//! `tools/codex/mod.rs` first calls `files` to register these files so other kinds can read their
//! switches. It calls `kind` last to build the configuration files tab. `rows.rs` turns keys into
//! rows, and `in_project.rs` handles project configuration files.

/// The project's own configuration file, with a reason for each key that has no effect.
mod in_project;
/// Organizes registered sources and supplies configuration layers to the shared rules.
mod layers;
/// Value merging, keys that projects can't set, and values enforced by the administrator.
pub(in crate::tools::codex) mod merge;
/// Root markers and the chain of configuration files from the project root to the working
/// directory.
mod project_root;
/// Checks the structure of managed requirements and the availability of local directories.
mod requirements;
/// Turns configuration keys into rows and supplies the descriptions beside each key in the full
/// file.
mod rows;
/// The project's effective settings table.
mod settings;
/// Settings that cause Codex to reject the entire configuration.
pub(super) mod startup;
/// Keys left unused because of other settings.
mod unused;
/// Values Codex can't read.
mod values;
pub(super) use layers::Effective;
/// Merged values with their original files and complete subtrees.
pub(super) use merge::{LayerKeys, Value};
pub(super) use project_root::{filename, folders};
pub(super) use values::{plain, verified};

use std::path::{Path, PathBuf};

// Used by `tools/codex/project.rs` when reading project configuration files.
pub(super) use in_project::in_project;
// The Codex adapter passes these labels to `scan/open.rs` for full-file annotations.
pub(crate) use rows::labels;
use rows::rows_of_file;

use crate::fs::paths::{self, Roots};
use crate::model::{
    ConfigDomain, ConfigIgnored, Detail, FileRole, Kind, KindId, Source, Use, UseHow, UseState,
};
use crate::reading::Builder;

/// The file name suffix for profiles (see "Profiles" in
/// <https://learn.chatgpt.com/docs/config-file/config-advanced>).
const PROFILE_SUFFIX: &str = ".config.toml";

/// Registered sources and merge context for one setup. Cards use the file IDs, and readers query
/// the same parsed layers.
#[derive(Clone)]
pub(super) struct Files {
    /// Registered configuration layers in ascending order of precedence.
    layers: Vec<layers::Layer>,
    /// Layers of managed requirements, separate from ordinary configuration.
    required: Vec<layers::Layer>,
    /// A read error, type error, or source conflict in the applicable requirements makes it
    /// impossible to determine what's enabled.
    requirements_unknown: bool,
    pub managed: Option<String>,
    /// Configuration from system preferences. Unmanaged values keep their card but don't
    /// participate in the merge.
    pub preference: Option<String>,
    /// Managed requirements from system preferences.
    pub required_preference: Option<String>,
    /// Configuration registered in order from the project root to the working directory.
    pub projects: Vec<(String, LayerKeys)>,
    /// Requirements enforced by the administrator in `/etc/codex/requirements.toml`.
    pub requirements: Option<String>,
    /// Machine defaults in `/etc/codex/config.toml`.
    pub system: Option<String>,
    /// User settings in `config.toml` in this setup's directory.
    pub user: Option<String>,
    /// The `<name>.config.toml` profiles in the same directory.
    pub profiles: Vec<String>,
}

/// Registers the configuration files for a setup and records each file's role for the tool
/// (`FileRole`). Skips optional files confirmed to be missing.
pub(super) fn files(roots: &Roots, home: &Path, b: &mut Builder) -> Files {
    let system = roots.system_path(super::SYSTEM_FOLDER);
    let requirements = register(
        system.join("requirements.toml"),
        FileRole::CodexRequirements,
        b,
    );
    // This `system` shadows the directory path above. From here on, it holds the machine
    // configuration file ID.
    let system = register(system.join("config.toml"), FileRole::CodexSystemConfig, b);
    let user = register(home.join("config.toml"), FileRole::CodexConfig, b);
    // TOML files in this directory whose names end in `.config.toml` are profiles.
    let profiles = b
        .files_in(home, "toml")
        .into_iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(PROFILE_SUFFIX))
        })
        .filter_map(|p| register(p, FileRole::CodexProfile, b))
        .collect();
    let mut files = Files {
        requirements,
        system,
        user,
        profiles,
        managed: register(
            roots
                .system_path(super::SYSTEM_FOLDER)
                .join("managed_config.toml"),
            FileRole::CodexManagedConfig,
            b,
        ),
        preference: preference(crate::PreferenceKey::CodexConfig, b),
        required_preference: preference(crate::PreferenceKey::CodexRequirements, b),
        projects: Vec::new(),
        layers: Vec::new(),
        required: Vec::new(),
        requirements_unknown: false,
    };
    if let Some(id) = &files.preference {
        b.set_role(id, FileRole::CodexManagedConfig);
    }
    if let Some(id) = &files.required_preference {
        b.set_role(id, FileRole::CodexRequirements);
    }
    files.refresh(b);
    files
}

/// Registers original configuration sources, including those whose status is unknown. Ignores a
/// failed path lookup only when the file is confirmed missing.
fn register(path: PathBuf, role: FileRole, b: &mut Builder) -> Option<String> {
    if paths::missing(&path) {
        return None;
    }
    let id = b.file(&path);
    b.set_role(&id, role);
    Some(id)
}

/// Registers the project's `.codex/config.toml`. A file confirmed missing has no ID to register.
pub(super) fn project_file(dir: &Path, b: &mut Builder) -> Option<String> {
    register(
        dir.join(".codex/config.toml"),
        FileRole::CodexProjectConfig,
        b,
    )
}

/// Returns a `Use` for each switch in `config.toml` that turns a feature on or off. The text reads
/// `key = value`, and clicking it opens the key's row. Each entry in `keys` lists the names to
/// follow from the top level down. Omits keys that aren't set.
pub(super) fn switches(effective: &Effective, keys: &[&[&str]]) -> Vec<Use> {
    let Some(root) = effective.resolved() else {
        return Vec::new();
    };
    keys.iter()
        .filter_map(|names| {
            let value = root.at(names)?;
            Some(Use {
                problem: None,
                written: None,
                how: UseHow::Switch,
                text: format!("{} = {}", names.join("."), value.display().text),
                state: UseState::Found,
                item: effective.files.source_item(value, names),
                file: None,
            })
        })
        .collect()
}

/// Builds the configuration files tab with one card per file and one row per key. `home` is the
/// setup directory. `others` holds the MCP, hook, and plugin kinds already read so rows containing
/// named items can list them. Managed requirements also get separate rows and use their own
/// catalog.
pub(super) fn kind(
    roots: &Roots,
    home: &Path,
    files: &Files,
    others: &[&Kind],
    b: &mut Builder,
) -> Kind {
    let mut cards: Vec<String> = Vec::new();
    let mut items = Vec::new();
    let mut unread = Vec::new();
    let ordinary = files
        .system
        .iter()
        .chain(&files.managed)
        .chain(&files.preference)
        .map(|id| (id, Source::Managed, ConfigDomain::Config))
        .chain(
            files
                .user
                .iter()
                .chain(&files.profiles)
                .map(|id| (id, Source::User, ConfigDomain::Config)),
        );
    let required = files
        .requirements
        .iter()
        .chain(&files.required_preference)
        .map(|id| (id, Source::Managed, ConfigDomain::Requirements));
    let system = roots.system_path(super::SYSTEM_FOLDER);
    for (id, source, domain) in required.chain(ordinary) {
        cards.push(id.clone());
        unread.extend(b.is_broken(id).then(|| id.clone()));
        let folder = if source == Source::Managed {
            &system
        } else {
            home
        };
        let mut rows = rows_of_file(
            roots,
            folder,
            id,
            (source, domain, LayerKeys::All, None),
            others,
            b,
        );
        if matches!(
            b.origin(id),
            Some(crate::model::FileOrigin::Preference { forced: false, .. })
        ) {
            for item in &mut rows {
                if let Detail::ConfigKey(key) = &mut item.detail {
                    key.ignored = Some(ConfigIgnored::UnmanagedPreference);
                }
            }
        }
        items.extend(rows);
    }
    Kind {
        id: KindId::CodexConfig,
        files: cards,
        items,
        unread,
    }
}

/// Registers a preference as inactive first. Once confirmed as a value enforced by the
/// administrator, registers it again as an active source. Both registrations use the same query
/// result.
fn preference(key: crate::PreferenceKey, b: &mut Builder) -> Option<String> {
    b.idle(true);
    let id = b.preference_file(key);
    b.idle(false);
    if id.as_deref().is_some_and(|id| layers::is_forced(id, b)) {
        b.preference_file(key);
    }
    id
}
