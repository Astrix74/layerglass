//! Layerglass scans AI coding tool configurations and sessions without running programs, writing
//! files, or accessing the network. The macOS app passes the client selection, temporary directory,
//! and session database copier to [`scan_with_project_databases()`]. Windows calls
//! [`scan_with_preview()`] to preview a directory temporarily.
//!
//! Both entry points return a [`Scan`]. After retrieving the report from [`Scan::report`], callers
//! use registered IDs to open files, view sessions, or reveal secrets. `tests/sources/read_only.rs`
//! compares file contents in temporary directories before and after scans and queries.

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();

/// Path, file, and directory operations restricted by volume boundaries.
mod fs;
/// Shared operations for tool readers, including registering files, listing directories, finding
/// paths in commands, and describing what to watch.
mod reading;
/// File registration, contents, authorization, and identity checks.
mod sources;

/// Arguments and output formats for asking a tool to run a task. Contains only data and never
/// starts a program.
pub mod agents;
/// The catalog of official kinds, with English and Chinese names, documentation links, and brief
/// descriptions.
mod catalog;
/// Formats Layerglass parses itself, including JSON, TOML, Markdown, and workflow script `meta`
/// blocks.
mod format;
/// Report types and their JSON representations.
pub mod model;
/// Identifies secrets for masking before any text leaves the core.
mod redact;
/// Rules that use only the report to list projects, identify sharing, resolve name conflicts, and
/// produce diagnostics.
pub mod rules;
/// A scan that produces a report and supports opening files, finding text, and revealing secrets by
/// ID afterward.
mod scan;
/// Scores and groups matching lines from the report and files based on the search text.
pub mod search;
/// Session lists, timelines, and step contents are read on demand for browsing and reviews.
mod sessions;

pub use catalog::keybindings::{
    action_sentence as keybinding_action, context_sentence as keybinding_context,
};
pub use fs::paths::{Roots, real_file};
pub use fs::read_scope::{
    LOCAL_VOLUME_FLAG, MountedVolume, ReadScope, local_path, open_local_directory,
};
#[cfg(unix)]
pub use fs::read_scope::{open_local_subdirectory, read_local_entry};
pub use model::error::Error;
pub use model::ids::project_id;
pub use redact::mask;

pub use reading::setups::same_folder;
pub use reading::{WatchPath, change_matters};
#[cfg(target_os = "macos")]
pub use scan::ConfigurationEvents;
pub use scan::installations::installations;
pub use scan::{
    ResourceReference, Scan, scan, scan_for_clients, scan_with_preferences, scan_with_preview,
    scan_with_project_databases,
};
pub use sessions::{Session, SessionCloner, SessionError, SessionList};
pub use sources::PreviewDirectory;
pub use sources::preferences::{
    NoPreferences, PreferenceKey, PreferenceValue, Preferences, SystemPreferences,
};
pub use sources::text::{masked_file, masked_file_pair, sensitive};
pub use tools::{
    CheckedPlace, KindPlace, agent_login, all_files_docs, checked_places, field_sentence,
    hook_events, is_registered_docs, is_tool_folder, item_docs, kind_docs, kind_info, kind_place,
    reads_sessions, runs_agent, setting_sentence, setting_topics, tool_name,
};

/// Each tool's scan interface and the single registry of tools.
mod tools;

#[cfg(test)]
#[path = "../tests/unit/machine.rs"]
mod machine;
#[cfg(test)]
#[path = "../tests/unit/sample_adapter.rs"]
mod sample_adapter;
