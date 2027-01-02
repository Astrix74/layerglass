//! Fixed sources of Claude settings files. Sorts each file group by filename and leaves precedence
//! among the remote cache, MDM, and file groups to the shared rules. The official documentation
//! confirms the remote cache, managed preferences domain, and file groups at
//! <https://code.claude.com/docs/en/managed-settings>.

use super::SourceFile;
use crate::fs::paths::{self, Roots};
use crate::model::{FileRole, Source};
use crate::reading::Builder;
use crate::tools::claude::settings::rules::ManagedSource;
use std::path::{Path, PathBuf};

/// Settings files for one setup. Holds the original documents for the duration of the scan.
pub(crate) struct Files {
    /// IDs of all managed files, used for file cards and read error messages.
    pub managed: Vec<String>,
    /// The personal settings.json file.
    pub user: Option<String>,
    /// The separate global configuration file containing project and sign-in records.
    pub global: Option<String>,
    /// File cards on the settings page and their respective roles.
    pub(super) cards: Vec<(String, FileRole, Source)>,
    /// File trees borrowed by the rules and omitted from the report.
    pub(super) documents: Vec<SourceFile>,
}

/// Registers existing files at fixed source locations. Keeps cards even for unreadable files.
pub(crate) fn files(roots: &Roots, home: &Path, global: &Path, b: &mut Builder) -> Files {
    let mut files = Files {
        managed: Vec::new(),
        user: None,
        global: None,
        cards: Vec::new(),
        documents: Vec::new(),
    };
    let cache = home.join("remote-settings.json");
    files.add(
        b,
        &cache,
        FileRole::ManagedSettings,
        Source::Managed,
        Some(ManagedSource::RemoteCache),
    );
    mdm(&mut files, roots, b);
    let system = crate::tools::claude::managed_path(roots, "");
    for path in std::iter::once(system.join("managed-settings.json"))
        .chain(json_files(&system.join("managed-settings.d")))
    {
        files.add(
            b,
            &path,
            FileRole::ManagedSettings,
            Source::Managed,
            Some(ManagedSource::FileGroup),
        );
    }
    files.user = files.add(
        b,
        &home.join("settings.json"),
        FileRole::UserSettings,
        Source::User,
        None,
    );
    files.global = files.add(b, global, FileRole::GlobalConfig, Source::User, None);
    // Both sources are personal. Reserve position 0 for legacy values. Skip the settings layer if
    // there are no legacy values or the global file is unreadable.
    if let Some(id) = &files.global
        && let Some(opened) = b.open(id)
        && let Some(node) = opened.loaded.node()
        && super::keys::LEGACY
            .iter()
            .any(|key| node.get(key).is_some())
    {
        files
            .documents
            .push(SourceFile::new(b, id, Source::User, None, 0));
    }
    files.add(
        b,
        &home.join("keybindings.json"),
        FileRole::Keybindings,
        Source::User,
        None,
    );
    files
}

/// The file on disk for the MDM preferences domain. User and device candidates share the same
/// filename.
const MDM_FILE: &str = "com.anthropic.claudecode.plist";

/// The installed version of Claude Code (2.1.322) tries account-level managed preferences before
/// the device-level file. Lists all original candidates but considers only the first file that
/// parses as a dictionary when choosing the managed source.
fn mdm(files: &mut Files, roots: &Roots, b: &mut Builder) {
    let folder = roots.system_path("Library/Managed Preferences");
    b.watch_names(folder.clone(), &[MDM_FILE]);
    let user_folder = roots
        .user_name
        .as_deref()
        .filter(|name| {
            !name.is_empty() && !name.contains(['/', '\0']) && *name != "." && *name != ".."
        })
        .map(|name| {
            let user = folder.join(name);
            // The first policy delivery can create the account directory. Events in the parent
            // directory must trigger a reread too.
            b.watch_tree(folder.clone());
            user
        });
    let mut selected = false;
    for path in user_folder
        .map(|folder| folder.join(MDM_FILE))
        .into_iter()
        .chain([folder.join(MDM_FILE)])
    {
        if paths::real_file(&path).is_none() {
            continue;
        }
        let id = b.plist_file(&path);
        let valid = b.open(&id).is_some_and(|opened| {
            opened
                .loaded
                .node()
                .is_some_and(|node| node.members().is_some())
        });
        files.register(
            b,
            id,
            FileRole::ManagedSettings,
            Source::Managed,
            Some(ManagedSource::Mdm),
        );
        if let Some(source) = files.documents.last_mut() {
            source.selected = valid && !selected;
        }
        selected |= valid;
    }
}

impl Files {
    /// Only a damaged source that participates in the merge prevents local provider detection.
    pub(in crate::tools::claude) fn has_unreadable_source(&self, b: &Builder) -> bool {
        self.documents.iter().any(|source| source.unresolved(b))
    }

    /// Registers an existing file on disk and keeps its parsed contents for the rules.
    fn add(
        &mut self,
        b: &mut Builder,
        path: &Path,
        role: FileRole,
        source: Source,
        managed: Option<ManagedSource>,
    ) -> Option<String> {
        if paths::real_file(path).is_none() && !crate::fs::disk::is_link(path) {
            return None;
        }
        let id = b.file(path);
        self.register(b, id.clone(), role, source, managed);
        Some(id)
    }

    /// Registers a source that already has an ID. Shortcuts and global records keep their own cards
    /// and stay out of the settings merge.
    fn register(
        &mut self,
        b: &mut Builder,
        id: String,
        role: FileRole,
        source: Source,
        managed: Option<ManagedSource>,
    ) {
        b.set_role(&id, role);
        if source == Source::Managed {
            self.managed.push(id.clone());
        }
        if matches!(role, FileRole::ManagedSettings | FileRole::UserSettings) {
            let order = self.documents.len() + 1;
            self.documents
                .push(SourceFile::new(b, &id, source, managed, order));
        }
        self.cards.push((id, role, source));
    }
}

/// Lists nonhidden `.json` files in `dir` by filename (see "Split a file-based policy across teams"
/// in managed-settings and terminal-config for themes). Returns an empty list if the directory is
/// missing.
pub(super) fn json_files(dir: &Path) -> Vec<PathBuf> {
    // List the real directory the symbolic link points to, but build the returned paths from `dir`.
    let Some(real) = paths::real_dir(dir) else {
        return Vec::new();
    };
    let Ok(entries) = crate::fs::disk::read_dir(&real) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .flatten()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| dir.join(n))
        .filter(|p| paths::real_file(p).is_some())
        .collect()
}
