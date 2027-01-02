//! A folder on disk, displayed as a tree in the detail column.
//!
//! `reading/folder_tree.rs` builds the tree. Skills, plugins, and Codex memory folders store it in
//! the item's `detail`. See `model/mod.rs` for the attributes on these types.

use serde::Serialize;

/// A registered directory for a skill, plugin, or Codex memory. The snapshot includes a limited
/// preview. Opening the directory reads its actual entries by `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// The directory ID used as the user opens successive levels. The snapshot stores the actual
    /// root at scan time under this ID.
    pub id: String,
    /// The displayed path, such as `~/.claude/skills/deploy`.
    pub path: String,
    /// The final destination as displayed if the path is a symbolic link.
    pub link_to: Option<String>,
    /// Directories and files in the initial preview, with parents before children. Callers can use
    /// the directory ID to read beyond the preview.
    pub entries: Vec<FolderEntry>,
    /// The number of files already listed in the preview. This count can't tell whether a directory
    /// is worth opening.
    pub files: u32,
    /// The initial traversal exhausted the preview budget. The directory can still be browsed one
    /// page at a time.
    pub cut: bool,
}

/// A directory reached through a symbolic link. Its files aren't themselves links, so the link is
/// recorded separately and shown beside the directory heading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FolderLink {
    /// The path the tool uses, such as `~/.claude/skills`.
    pub path: String,
    /// The actual location, such as `~/dotfiles/skills`.
    pub target: String,
}

/// A file or subfolder. The tree is a flat list with `depth` indicating each level for indentation
/// in the interface. UniFFI records passed to Swift can't contain records of their own type, so the
/// list avoids nesting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[serde(rename_all = "camelCase")]
pub struct FolderEntry {
    pub name: String,
    /// The depth within the folder, with 0 for entries at the top level.
    pub depth: u32,
    /// The file ID, or `None` for a subfolder.
    pub file: Option<String>,
    /// A subfolder listed without expanding it because it isn't a configuration directory (for
    /// example, `node_modules`) or is already too deep.
    pub unlisted: bool,
    /// The item ID if the report has a separate item row from this file.
    pub item: Option<String>,
}

impl Folder {
    /// Returns the first file ID in the preview, or `None` if the preview contains no files. This
    /// can locate the source of a Codex plugin that lacks a declaration or registration file.
    pub(crate) fn first_file(&self) -> Option<String> {
        self.entries.iter().find_map(|entry| entry.file.clone())
    }
}

/// A row the user sees when expanding a registered directory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DirectoryRow {
    pub id: String,
    /// A location-based ID that stays stable when contents change. Even entries whose masked names
    /// look identical have distinct IDs. The interface uses them to remember which directories the
    /// user expanded.
    pub place: String,
    /// The name in the current directory, preserving the symbolic link entry.
    pub name: String,
    /// A directory, a file, or the reason the entry can't be accessed further.
    pub kind: DirectoryRowKind,
    /// A file already registered in the configuration report. Uses the source viewer with the full
    /// set of marks.
    pub report_file: Option<String>,
}

/// Entry types and read limits that can be determined when expanding a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum DirectoryRowKind {
    /// A directory within the verified root that can be expanded further.
    Folder,
    /// A regular file within the verified root.
    File,
    /// A symbolic link points back to an ancestor on the current branch.
    Cycle,
    /// The link points outside the registered root.
    Outside,
    /// The entry is temporarily unreadable, offline, or not a regular file.
    Unavailable,
}

/// A page of entries from one directory. Each request checks the identity of only the entries on
/// this page. It doesn't read the contents of dependencies or hidden subdirectories.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DirectoryPage {
    /// Entries in deterministic order by name on disk.
    pub rows: Vec<DirectoryRow>,
    /// The position where the next page starts. Absent at the end of the directory.
    pub next: Option<u64>,
}
