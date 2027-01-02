//! Queries over a completed report cover changes, sidebar projects, item references, shared
//! sources, and diagnostics. Each tool's configuration rules live in its own directory under
//! `tools/`. The app interface and future entry points share these results. Computations use
//! in-memory values supplied by the caller and follow this crate's `clippy.toml` restrictions.
//!
//! Only the report in `model` and the catalog in `catalog` are consulted. Nothing reads from disk.
//! Result types live in `model/rules.rs` and search lives in `search/`.

/// Identifies what changed on screen between reads.
mod change;
/// Computes inline configuration diagnostics from evidence already read.
mod diagnostics;
/// The configuration in effect for a project.
mod effective;
/// Groups the tools' source entry points by file identity.
mod identities;
/// Rule results ready for the client in the selected scope.
mod presentation;
/// The project list in the sidebar.
mod projects;
/// The order in which instruction files load on the project page.
mod read_order;
/// Reuses effective results within each configuration scope.
mod scope;
/// Checks whether two tools read the same file.
mod shared;
pub use scope::{project_view, setup_context, setup_relations};
/// Identifies the setup displayed for each tool.
mod shown;
/// Tracks what each item uses and what imports it.
mod uses;

pub use change::report_change;
pub use diagnostics::{project_configuration, setup_diagnostics};
pub use effective::{effective_files, effective_kinds};
pub(crate) use effective::{files_for_kinds, settle_subagents};
pub use projects::project_rows;
pub(crate) use projects::unsorted_rows;
pub use read_order::read_order;
pub use shared::shared_with;
pub(crate) use shown::project_at;
pub use shown::shown_setup;
pub use uses::used_by;
