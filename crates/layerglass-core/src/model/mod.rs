//! Types for configuration and sessions. A scan collects configuration in a [`Report`]. Session
//! lists are queried separately by setup ID. `report.rs` defines tools and setups, and `kind.rs`
//! defines kinds and items.
//!
//! The model stores stable numeric IDs in [`ToolId`]. The tool registry maps IDs to and from the
//! names used for persistence. Serialization uses these names, but the model itself doesn't depend
//! on the registry module. With `ffi` enabled, `cfg_attr` adds UniFFI derives to expose records
//! and enums to Swift. `Group` becomes `ItemGroup` to avoid a name clash with SwiftUI.
//!
//! Serde's `rename_all` sets the spelling of field or variant names in JSON. For enums with
//! `#[serde(tag = "k")]`, the `k` field identifies the variant alongside its data.
//!
//! An item's display text comes from just three sources. Its file supplies the name, first heading,
//! and values. Official documentation informs the interface copy and the descriptions looked up by
//! ID in `catalog/`. The third source is calculated numbers.

/// Reasons a tool can fail to carry out a task.
mod agent;
/// The name, documentation link, and description of each official kind in the catalog.
mod catalog;
/// Item data specific to Codex, including configuration keys, the memory directory, and command
/// rules.
mod codex;
/// Native categories, scopes, and decisions about what takes effect for tools that read individual
/// files.
pub mod declaration;
/// Diagnostics on the configuration page and their sources.
mod diagnostic;
/// Item data for output styles, MCP servers, subagents, dynamic workflows, and hooks.
mod extensions;
/// Fields as written in files and their locations in large files.
mod field;
/// Metadata, parse error locations, file-wide marks, and syntax highlighting for scanned files.
mod file;
/// Where file content comes from and whether the system enforces a preference.
mod file_origin;
/// The folder tree shown in the detail column.
mod folder;
/// Evidence of a tool's installation and the clients it provides.
mod installation;
/// Official kinds, items, and what each item points to.
mod kind;
/// Item data for instruction files.
mod memory;
/// Plugins and the language servers they provide.
mod plugin;
/// Projects a tool records and what each project adds.
mod project;
/// The top level of the report, covering tools, setups, and providers.
mod report;
/// Inputs and outputs of the rules layer, including the setup on screen, a row in the project list,
/// and changes between reads.
mod rules;
/// Search inputs and outputs, including parsed queries, individual results, and result groups.
mod search;
/// Sessions, steps, and message bodies on the sessions page.
mod session;
/// The runtime environment, usage, and configuration for an entire session.
mod session_info;
/// A step's result summary, facts, and triggered hooks.
mod session_step;
/// Settings keys and values, keyboard shortcuts, and custom themes.
mod setting;
/// Skills and legacy commands.
mod skill;

// Re-export each file's types from `model` so callers don't need to know which file defines them.
pub use agent::*;
pub use catalog::*;
pub use codex::*;
pub use diagnostic::*;
pub use extensions::*;
pub use field::*;
pub use file::*;
pub use file_origin::*;
pub use folder::*;
pub use installation::*;
pub use kind::*;
pub use memory::*;
pub use plugin::*;
pub use project::*;
pub use report::*;
pub use rules::*;
pub use search::*;
pub use session::*;
pub use session_info::*;
pub use session_step::*;
pub use setting::*;
pub use skill::*;

/// Errors opening a file by ID or revealing a secret.
pub(crate) mod error;
/// Stable IDs based on a hash of each item's identity, independent of list order.
pub(crate) mod ids;
