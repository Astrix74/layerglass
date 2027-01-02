//! The reading process shared by all tool readers. `scan` creates a [`Builder`] for each scan and
//! passes it to each tool in turn. Tools use it to register files, list directories, find paths in
//! commands, read hooks and front matter, and specify paths to watch. Once all reads finish,
//! `Builder` returns [`Collected`] and `scan` uses it to build the snapshot.
//!
//! This layer knows nothing about individual tools or how a scan is organized.

/// The "Source files" tab for a setup.
pub(crate) mod all_files;
/// The `Builder` readers use to register files. It returns the collected data at the end of the
/// scan.
mod builder;
/// Paths in commands for hooks, MCP, status lines, and similar features that point to files on this
/// Mac.
pub(crate) mod command;
/// Definitions in a file and any problems with them.
mod definitions;
/// Resource directories that can be expanded one level at a time by ID.
pub(crate) mod directory;
/// The source, revision, and status of a registered file.
mod entry;
/// A short preview shown first when opening a larger file.
mod first_screen;
/// Directories reached through symbolic links on the way to registered files.
mod folder_links;
/// Resource roots and bounded directory previews for skills, plugins, and memory.
pub(crate) mod folder_tree;
/// Fields in Markdown front matter, read from text with secrets masked.
pub(crate) mod frontmatter;
/// Hook syntax shared by Claude Code and Codex, organized by event, matcher group, and handler.
pub(crate) mod hook_handlers;
/// Masking, line numbers, and report values for items in a parsed configuration tree.
mod json_file;
/// Lists files for a kind according to directory traversal rules.
mod listing;
/// Registration of regular files, plists, and system preferences.
mod registration;
/// The setups for a tool, including the default, those specified by environment variables, and
/// those added by the user.
pub(crate) mod setups;
/// Reads a skill directory and rolls back the read if the directory changes midway.
mod skill_reading;
/// Paths to watch and changes that warrant another read.
pub(crate) mod watch;
/// Registration of paths for readers to watch.
mod watching;

pub(crate) use builder::{Builder, Collected, Touched};
pub(crate) use definitions::{Defined, DefinitionPlace, DocumentedKey};
pub(crate) use directory::OpenedRoot;
pub(crate) use entry::FileEntry;
pub(crate) use json_file::{JsonFile, Opened};
pub use watch::{WatchPath, change_matters};

#[cfg(test)]
#[path = "../../tests/unit/reading/skill_files.rs"]
mod skill_files;
