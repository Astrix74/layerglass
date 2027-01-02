//! The project's own settings files and the effective value of each key after merging them with the
//! setup's settings.
//!
//! The reader in `project/kinds.rs` first registers project sources with `project_files`, then
//! calls the shared `settings::resolve` to determine effective values. The `in_project` reader
//! preserves each file's rows as written. The `project_settings` function uses the same effective
//! tree to build the project's merged table.
//!
//! See <https://code.claude.com/docs/en/settings> ("Settings files", "Settings precedence", and
//! "Where Claude Code keeps the local file in a git repository").

use std::path::{Path, PathBuf};

use super::pointers::Pointed;
use super::{keys_of, setting};
use crate::fs::paths::{self, Roots};
use crate::model::{Detail, FileRole, Kind, KindId, SettingTrust, Source};
use crate::reading::Builder;
use crate::sources::repo;
use crate::tools::claude::project::Trust;

/// The project's own settings files, identified by file ID (see "Settings files" and "Where Claude
/// Code keeps the local file in a git repository" in settings).
pub(crate) struct ProjectFiles {
    /// The shared `.claude/settings.json` in the project directory.
    pub project: Option<String>,
    /// Local `.claude/settings.local.json` files in increasing priority, starting with the one
    /// earlier versions left in the project directory, then the one at the repository root.
    pub local: Vec<String>,
    /// Complete original settings files borrowed while reading the project.
    pub(super) documents: Vec<super::SourceFile>,
}

/// The project's shared settings file relative to the project directory.
const SHARED_FILE: &str = ".claude/settings.json";
/// The user's local project settings file relative to the project directory or repository root.
const LOCAL_FILE: &str = ".claude/settings.local.json";

/// Registers existing settings files for project `dir` and labels each by role. Reads shared
/// settings from the project directory. Looks for local settings at the repository root (the main
/// checkout's root for worktrees) unless that root is the home folder. Also reads local files left
/// in the project directory by earlier versions.
pub(crate) fn project_files(
    roots: &Roots,
    dir: &Path,
    trust: Trust,
    b: &mut Builder,
) -> ProjectFiles {
    // If the file exists, register it, label its role, and return its ID.
    let mut read = |path: PathBuf, role: FileRole| {
        (paths::real_file(&path).is_some() || crate::fs::disk::is_link(&path)).then(|| {
            let id = b.file(&path);
            b.set_role(&id, role);
            id
        })
    };
    let project = read(dir.join(SHARED_FILE), FileRole::ProjectSettings);
    let in_folder = dir.join(LOCAL_FILE);
    // Avoid counting the file at the main checkout's root separately if it's the same as the
    // project directory file. Skip the root lookup if the root is the home folder because its
    // `.claude` directory belongs to this setup.
    let repository = repo::of(roots, dir);
    let at_root = repository
        .as_ref()
        .filter(|repo| repo.main != roots.home)
        .map(|repo| repo.main.join(LOCAL_FILE))
        .filter(|path| *path != in_folder);
    // Start with the lower-priority file in the project directory, then the one at the repository
    // root.
    let local_paths: Vec<_> = [Some(in_folder), at_root]
        .into_iter()
        .flatten()
        .filter_map(|path| read(path.clone(), FileRole::LocalSettings).map(|id| (path, id)))
        .collect();
    let local: Vec<_> = local_paths.iter().map(|(_, id)| id.clone()).collect();
    let documents = project
        .iter()
        .map(|id| (id, Source::Project))
        .chain(local.iter().map(|id| (id, Source::Local)))
        .enumerate()
        .map(|(order, (id, source))| {
            let state = if source == Source::Project {
                if trust.own {
                    SettingTrust::Satisfied
                } else {
                    SettingTrust::Required
                }
            } else if let Some((path, _)) = local_paths.iter().find(|(_, file)| file == id) {
                super::local_trust::local(dir, trust, path, b)
            } else {
                SettingTrust::Required
            };
            let mut document = super::SourceFile::new(b, id, source, None, order);
            document.trust = state;
            // Trusting a project doesn't prove the user wrote its local settings. Only a file Git
            // confirms is untracked can expand the paths available for reading and writing.
            if source == Source::Local
                && repository.is_some()
                && let Some((path, _)) = local_paths.iter().find(|(_, file)| file == id)
                && let Some(filesystem) = document
                    .opened
                    .as_ref()
                    .and_then(|o| o.loaded.node()?.get("sandbox")?.get("filesystem"))
                && (filesystem.get("allowRead").is_some() || filesystem.get("allowWrite").is_some())
            {
                document.tracking = super::local_trust::tracking(path, b);
            }
            document
        })
        .collect();
    ProjectFiles {
        project,
        local,
        documents,
    }
}

/// The settings tab on the project page shows one card per project settings file and one row per
/// key. The project's settings files are in `own` and its trust status is `trust`. Authorization
/// keys use the trust status computed by `project_files` for each file. Keys can link to themes
/// from `available`, output styles from `styles`, and hooks from `hooks`.
pub(crate) fn in_project(
    roots: &Roots,
    available: &Kind,
    own: &ProjectFiles,
    trust: Trust,
    styles: &Kind,
    hooks: &Kind,
    b: &mut Builder,
) -> Kind {
    let slugs = available
        .items
        .iter()
        .filter(|item| matches!(&item.detail, Detail::Theme(_)))
        .map(|item| (item.name.clone(), (item.id.clone(), item.file.clone())))
        .collect();
    let pointed = Pointed {
        roots,
        themes: slugs,
        styles,
        hooks,
    };
    let cards = own
        .project
        .iter()
        .map(|id| (id, FileRole::ProjectSettings, Source::Project))
        .chain(
            own.local
                .iter()
                .map(|id| (id, FileRole::LocalSettings, Source::Local)),
        );
    let mut items = Vec::new();
    let mut files = Vec::new();
    let mut unread = Vec::new();
    for (id, role, source) in cards {
        files.push(id.clone());
        unread.extend(b.is_broken(id).then(|| id.clone()));
        let Some(opened) = b.open(id) else {
            continue;
        };
        let Some(read) = opened.json() else {
            continue;
        };
        for found in keys_of(role, read.node) {
            if found.row {
                let mut item = setting(&read, role, source, &found, &pointed, b);
                if let Detail::Setting(setting) = &mut item.detail {
                    let path: Vec<_> = found
                        .chain
                        .iter()
                        .map(|member| member.name.as_str())
                        .collect();
                    if crate::tools::claude::settings::rules::requires_trust(&path) {
                        setting.trust = own
                            .documents
                            .iter()
                            .find(|file| file.file == *id)
                            .map(|file| file.trust)
                            .unwrap_or(SettingTrust::Required);
                    } else if path == ["autoMemoryDirectory"] && !trust.covered() {
                        setting.trust = SettingTrust::Required;
                    }
                }
                items.push(item);
            }
        }
    }
    Kind {
        id: KindId::Settings,
        files,
        items,
        unread,
    }
}
