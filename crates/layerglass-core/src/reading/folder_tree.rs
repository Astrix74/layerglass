//! Registers resource roots for skills, plugins, and memory, and preloads small directories for
//! search and initial expansion. Users can browse the remaining entries one level at a time using
//! IDs from the snapshot. Follows symbolic links to the actual directories (see "Symlinked folders"
//! at <https://code.claude.com/docs/en/skills>). Skills use `skill` to register the entry point
//! first. Plugins and Codex memory use `read`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::format::position::count;
use crate::fs::paths::{self, Roots};
use crate::fs::read_scope::FileType;
use crate::model::{Folder, FolderEntry};
use crate::reading::{Builder, OpenedRoot};

/// The maximum number of levels to visit below the root. The preview stops here even for a plugin's
/// `.venv` or a link to a large tree. Users can still expand deeper directories by ID.
const PREVIEW_DEPTH: usize = 8;
/// The maximum number of files and directories to list. Additional entries load in pages when the
/// user expands the directory.
const PREVIEW_ENTRIES: usize = 64;

/// System and tool markers omitted from the initial preview but visible when the user expands a
/// directory by ID. See "Cleanup of previous versions" at
/// <https://code.claude.com/docs/en/plugins/loading>. On 2026-11-04, `.in_use` appeared alongside
/// `.orphaned_at` on a physical Mac.
const NOT_CONTENT: [&str; 4] = [".git", ".DS_Store", ".in_use", ".orphaned_at"];

/// Dependencies Claude Code installs for the plugin (see "Node.js package dependencies" at
/// <https://code.claude.com/docs/en/plugins/loading>). The initial preview lists only the directory
/// name. Its contents load on expansion.
const NOT_OPENED: [&str; 1] = ["node_modules"];

/// Registers only the authorized resource root. Rechecks that the entry point is still in this
/// directory and defers reading its members until the user expands it.
pub(crate) fn deferred(
    dir: &Path,
    file: &str,
    entry: &crate::sources::Registered,
    b: &mut Builder,
) -> Option<Folder> {
    let key = (file.to_owned(), dir.to_owned());
    if let Some(folder) = b.deferred.get(&key) {
        return Some(folder.clone());
    }
    if crate::sources::private_path(dir) || crate::sources::home_or_ancestor(&b.roots().home, dir) {
        return None;
    }
    let scope = b.entries.get(file)?.source.registered_scope()?;
    let root = b.directory.open_root(dir, Some(scope))?;
    if crate::sources::private_path(&root.real)
        || crate::sources::home_or_ancestor(&b.roots().home, &root.real)
        || !entry.stamp.real.starts_with(&root.real)
        || !entry.current()
    {
        if root.added {
            b.directory.discard_root(&root.id);
        }
        return None;
    }
    let folder = Folder {
        id: root.id,
        path: b.roots().display(dir),
        link_to: crate::fs::disk::is_link(dir).then(|| b.roots().display(&root.real)),
        entries: Vec::new(),
        files: 0,
        cut: true,
    };
    b.deferred.insert(key, folder.clone());
    Some(folder)
}

/// Registers `dir` and builds the initial resource tree. `defined` maps file IDs to the items they
/// define, and `b` registers preloaded files. Users can browse other members by directory ID when
/// they expand the resource root later. Returns `None` if the local directory is unavailable.
pub(crate) fn read(
    roots: &Roots,
    dir: &Path,
    defined: &HashMap<String, String>,
    b: &mut Builder,
) -> Option<Folder> {
    let root = b.directory.open_root(dir, None)?;
    Some(preview(roots, dir, defined, b, root))
}

/// Registers the entry point before all other resources. If the directory can't be listed, still
/// checks the known entry file separately when the user has access.
pub(crate) fn skill(
    roots: &Roots,
    file: &Path,
    expected: &Path,
    b: &mut Builder,
) -> Option<(String, Option<Folder>)> {
    let dir = file.parent()?;
    let root = b.directory.open_root(dir, None);
    let start = b.begin_skill(root.as_ref());
    if let Some(id) = b.skill_file(file, expected, root.as_ref()) {
        let tree = root.map(|root| preview(roots, dir, &HashMap::new(), b, root));
        if tree
            .as_ref()
            .is_none_or(|folder| b.directory.current_root(&folder.id))
        {
            return Some((id, tree));
        }
    }
    // The root is no longer valid. Don't combine resources from different locations into one skill.
    b.discard_skill(start, dir);
    None
}

/// Enumerates a registered resource root using the same directory object as the entry point. The
/// handle stays out of the report and snapshot. Each root is enumerated only once per scan. Each
/// trusted project rereads personal skills and plugins and may change their switches, but the
/// directory contents are the same. If the same entry point starts pointing to another directory,
/// its ID changes and enumeration runs again.
fn preview(
    roots: &Roots,
    dir: &Path,
    defined: &HashMap<String, String>,
    b: &mut Builder,
    OpenedRoot {
        id, real, handle, ..
    }: OpenedRoot,
) -> Folder {
    if let Some(mut folder) = b.previews.get(&id).cloned() {
        // Usage records and items belong to the current kind and project, so don't reuse them from
        // the last read.
        for entry in &mut folder.entries {
            if let Some(file) = &entry.file {
                b.touch(file);
                entry.item = defined.get(file).cloned();
            }
        }
        return folder;
    }
    let mut walk = Walk {
        root: &real,
        defined,
        seen: HashSet::new(),
        entries: 0,
        files: 0,
        cut: false,
    };
    let mut entries = Vec::new();
    walk.entries(dir, 0, &mut entries, b, Some(handle));
    // Check whether `dir` itself is a symbolic link and, if so, record its target.
    let is_link = crate::fs::disk::is_link(dir);
    let folder = Folder {
        id,
        path: roots.display(dir),
        link_to: is_link.then(|| roots.display(&real)),
        entries,
        files: count(walk.files),
        cut: walk.cut,
    };
    b.previews.insert(folder.id.clone(), folder.clone());
    folder
}

/// Tracks item definitions and preview state during directory traversal.
struct Walk<'a> {
    /// The registered resource root. Links outside it can appear by name only.
    root: &'a Path,
    /// Maps each file ID to the ID of the item it defines.
    defined: &'a HashMap<String, String>,
    /// Real directories already visited. A symbolic link back to one of them stops traversal along
    /// that path.
    seen: HashSet<PathBuf>,
    /// The number of files and directories listed so far.
    entries: usize,
    /// The number of files listed so far.
    files: usize,
    /// Whether a limit prevented any entries from appearing.
    cut: bool,
}

impl Walk<'_> {
    /// Reserves space for one more file or directory. Returns `false` once the list fills up and on
    /// every subsequent call.
    fn room(&mut self) -> bool {
        if self.entries >= PREVIEW_ENTRIES {
            self.cut = true;
            return false;
        }
        self.entries += 1;
        true
    }

    /// Appends the initial preview of `dir` to `out`, sorted by name with directories first.
    /// `depth` is the current level. Dependency directories and directories beyond the preload
    /// depth retain their names. `b` registers the preloaded files.
    fn entries(
        &mut self,
        dir: &Path,
        depth: usize,
        out: &mut Vec<FolderEntry>,
        b: &mut Builder,
        root: Option<std::fs::File>,
    ) {
        let handle = if let Some(handle) = root {
            self.seen.insert(self.root.to_owned());
            handle
        } else {
            let Some((real, mut entries)) =
                paths::resource_member(dir, self.root, FileType::Directory)
            else {
                return;
            };
            if real
                .strip_prefix(self.root)
                .ok()
                .is_none_or(crate::sources::text::private_resource)
                || crate::sources::text::sensitive(dir)
                || crate::sources::text::sensitive(&real)
                || !self.seen.insert(real.clone())
            {
                return;
            }
            let Ok(handle) = entries.open(&real, FileType::Directory) else {
                return;
            };
            handle
        };
        let Ok(names) = crate::fs::disk::directory_names(handle) else {
            return;
        };
        let mut names = preview_names(names);
        names.sort();
        // At each level, sort names and check only the first batch to avoid resolving links for
        // every name in a large directory. Some of those paths may be impossible to list, so report
        // truncation independently of how many slots remain.
        if names.len() > PREVIEW_ENTRIES {
            names.truncate(PREVIEW_ENTRIES);
            self.cut = true;
        }
        // Separate subdirectories from other entries, classifying symbolic links by their targets.
        let (folders, files): (Vec<String>, Vec<String>) = names
            .into_iter()
            .partition(|n| paths::real_dir(&dir.join(n)).is_some());
        for name in folders {
            if !self.room() {
                return;
            }
            // Skip the contents of dependency directories and directories beyond the depth limit.
            let unlisted = NOT_OPENED.contains(&name.as_str())
                || depth >= PREVIEW_DEPTH
                || crate::sources::text::private_resource(Path::new(&name));
            let path = dir.join(&name);
            out.push(FolderEntry {
                name: crate::redact::mask(&name),
                depth: count(depth),
                file: None,
                unlisted,
                item: None,
            });
            if !unlisted {
                self.entries(&path, depth + 1, out, b, None);
            }
        }
        for name in files {
            let path = dir.join(&name);
            if !self.room() {
                return;
            }
            let Some(file) = b.folder_file(&path, self.root) else {
                // Unverified entries don't count toward the preview limit.
                self.entries -= 1;
                continue;
            };
            if b.file_state(&file) == Some(crate::model::FileState::Sensitive) {
                self.entries -= 1;
                continue;
            }
            self.files += 1;
            out.push(FolderEntry {
                name: crate::redact::mask(&name),
                depth: count(depth),
                // The item this file defines. The detail column shows its kind beside the file.
                item: self.defined.get(&file).cloned(),
                file: Some(file),
                unlisted: false,
            });
        }
    }
}

/// Applies the same preview filters to the root directory and its subdirectories.
fn preview_names(names: impl Iterator<Item = std::io::Result<std::ffi::OsString>>) -> Vec<String> {
    names
        .flatten()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !NOT_CONTENT.contains(&name.as_str()))
        .collect()
}
